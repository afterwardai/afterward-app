//! Everything the app wants to tell the person: an inbox inside the app, and the system banner when allowed.
//!
//! The caller says what happened ([`Message`]) and what the person has switched on ([`Policy`]). This crate decides
//! whether it is kept, whether it interrupts, and never says the same thing twice in a row. The banner itself is
//! drawn by whatever [`Deliver`] the shell plugs in, so this crate knows nothing about the platform.
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

const KEEP: usize = 50;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Agent,
    Disk,
    Rule,
    Spend,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub kind: Kind,
    /// What it is about, for example "disk:low". The same key is not repeated before `quiet_for_ms` has passed.
    pub key: String,
    pub quiet_for_ms: u64,
    pub title: String,
    pub body: String,
    /// The screen that deals with it, as "area/page?key=value".
    pub route: String,
}

/// What the person switched on in Settings.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// Disk and task alerts.
    pub alerts: bool,
    pub agents: bool,
    pub rules: bool,
    /// Until this time nothing interrupts. The inbox still fills.
    pub paused_until_ms: u64,
}

impl Policy {
    fn allows(&self, kind: Kind) -> bool {
        match kind {
            Kind::Task | Kind::Disk | Kind::Spend => self.alerts,
            Kind::Agent => self.agents,
            Kind::Rule => self.rules,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub id: u64,
    pub kind: Kind,
    /// The inbox holds one note per key: newer news about the same thing replaces the old.
    pub key: String,
    pub title: String,
    pub body: String,
    pub route: String,
    pub at_ms: u64,
    pub read: bool,
}

pub trait Deliver: Send + Sync {
    fn deliver(&self, note: &Note);
}

#[derive(Default)]
struct Inner {
    next: u64,
    notes: Vec<Note>,
    said: HashMap<String, u64>,
    out: Option<Arc<dyn Deliver>>,
}

#[derive(Default)]
pub struct Center {
    inner: Mutex<Inner>,
}

impl Center {
    pub fn set_delivery(&self, out: Arc<dyn Deliver>) {
        lock(&self.inner).out = Some(out);
    }

    /// Returns the note when it was new and allowed.
    pub fn push(&self, m: Message, policy: &Policy, now_ms: u64) -> Option<Note> {
        let (note, out) = {
            let mut inner = lock(&self.inner);
            if !policy.allows(m.kind) {
                return None;
            }
            if inner.said.get(&m.key).is_some_and(|at| now_ms.saturating_sub(*at) < m.quiet_for_ms) {
                return None;
            }
            inner.said.insert(m.key.clone(), now_ms);
            inner.notes.retain(|n| n.key != m.key);
            inner.next += 1;
            let note =
                Note { id: inner.next, kind: m.kind, key: m.key, title: m.title, body: m.body, route: m.route, at_ms: now_ms, read: false };
            inner.notes.insert(0, note.clone());
            inner.notes.truncate(KEEP);
            let out = (now_ms >= policy.paused_until_ms).then(|| inner.out.clone()).flatten();
            (note, out)
        };
        // Outside the lock: a banner may take a while.
        if let Some(out) = out {
            out.deliver(&note);
        }
        Some(note)
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Note> {
        lock(&self.inner).notes.clone()
    }
    pub fn unread(&self) -> usize {
        lock(&self.inner).notes.iter().filter(|n| !n.read).count()
    }
    pub fn mark_all_read(&self) {
        lock(&self.inner).notes.iter_mut().for_each(|n| n.read = true);
    }
    pub fn dismiss(&self, id: u64) {
        lock(&self.inner).notes.retain(|n| n.id != id);
    }
    pub fn clear(&self) {
        lock(&self.inner).notes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Policy = Policy { alerts: true, agents: true, rules: true, paused_until_ms: 0 };

    #[derive(Default)]
    struct Banners(Mutex<Vec<String>>);
    impl Deliver for Banners {
        fn deliver(&self, n: &Note) {
            lock(&self.0).push(n.title.clone());
        }
    }

    fn message(kind: Kind, key: &str) -> Message {
        Message { kind, key: key.into(), quiet_for_ms: 1000, title: key.into(), body: String::new(), route: "today/briefing".into() }
    }

    fn center() -> (Center, Arc<Banners>) {
        let (c, b) = (Center::default(), Arc::new(Banners::default()));
        c.set_delivery(b.clone());
        (c, b)
    }

    #[test]
    fn it_goes_to_the_inbox_and_the_banner() {
        let (c, banners) = center();
        c.push(message(Kind::Disk, "disk:low"), &ON, 5000).unwrap();
        assert_eq!((c.list().len(), c.unread()), (1, 1));
        assert_eq!(lock(&banners.0).as_slice(), ["disk:low"]);
        c.mark_all_read();
        assert_eq!(c.unread(), 0);
    }

    #[test]
    fn the_same_thing_is_not_said_twice_too_soon() {
        let (c, _) = center();
        assert!(c.push(message(Kind::Disk, "disk:low"), &ON, 5000).is_some());
        assert!(c.push(message(Kind::Disk, "disk:low"), &ON, 5500).is_none());
        assert!(c.push(message(Kind::Disk, "disk:low"), &ON, 6000).is_some());
        // Said again, but listed once: the newer one.
        assert_eq!(c.list().len(), 1);
        assert_eq!(c.list()[0].at_ms, 6000);
    }

    #[test]
    fn one_note_can_be_dismissed() {
        let (c, _) = center();
        let first = c.push(message(Kind::Task, "a"), &ON, 5000).unwrap();
        c.push(message(Kind::Task, "b"), &ON, 5000).unwrap();
        c.dismiss(first.id);
        assert_eq!(c.list().len(), 1);
        assert_eq!(c.list()[0].key, "b");
    }

    #[test]
    fn a_switched_off_kind_is_dropped() {
        let (c, banners) = center();
        let off = Policy { agents: false, ..ON };
        assert!(c.push(message(Kind::Agent, "agent:1"), &off, 5000).is_none());
        assert!(c.list().is_empty() && lock(&banners.0).is_empty());
    }

    #[test]
    fn pause_keeps_the_note_but_shows_no_banner() {
        let (c, banners) = center();
        c.push(message(Kind::Task, "task:1"), &Policy { paused_until_ms: 10_000, ..ON }, 5000).unwrap();
        assert_eq!(c.list().len(), 1);
        assert!(lock(&banners.0).is_empty());
    }

    #[test]
    fn the_inbox_is_capped_newest_first() {
        let (c, _) = center();
        for i in 0..60 {
            c.push(message(Kind::Task, &format!("t{i}")), &ON, 5000);
        }
        assert_eq!(c.list().len(), KEEP);
        assert_eq!(c.list()[0].title, "t59");
        c.clear();
        assert!(c.list().is_empty());
    }
}
