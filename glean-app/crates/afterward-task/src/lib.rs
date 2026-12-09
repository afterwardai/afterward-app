//! Background work that the whole app can see: what is running, how far it is, and what it ended with.
//!
//! Wrap slow work in [`Registry::run`]. Inside it, [`progress`] and [`cancelled`] reach the task of the current
//! thread, so the code doing the work needs no extra arguments. [`Flights`] lets a second caller of the same slow
//! read wait for the first one instead of starting it again.
use serde::Serialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Finished tasks kept for the person to look back at.
const KEEP_FINISHED: usize = 20;

// A panic in one task must not take the whole list down with it.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What a piece of work is, before it starts.
#[derive(Debug, Clone, Default)]
pub struct Spec {
    /// Same key, same work: a new run replaces the last finished one in the list.
    pub key: String,
    pub title: String,
    /// The screen that shows this work, as "area/page".
    pub route: String,
    pub cancellable: bool,
    /// Show it even when it ends at once. For things that changed something, so they are never invisible.
    pub keep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// One item a task has dealt with, and whether it worked.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub id: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: u64,
    pub key: String,
    pub title: String,
    pub route: String,
    pub status: Status,
    /// While running, the current step. Afterwards, what it ended with or why it failed.
    pub note: String,
    pub done: u32,
    /// 0 when the work cannot say how far it is.
    pub total: u32,
    /// Items finished so far, in order, for screens that list them.
    pub steps: Vec<Step>,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    pub cancellable: bool,
}

struct Entry {
    task: Task,
    keep: bool,
    since: Instant,
    cancel: Arc<AtomicBool>,
}

type Listener = Arc<dyn Fn(&Task, u64) + Send + Sync>;

#[derive(Default)]
struct Inner {
    next: u64,
    entries: Vec<Entry>,
    listeners: Vec<Listener>,
}

pub struct Registry {
    /// Work shorter than this is not worth showing: cache hits and quick reads stay out of the way.
    quiet_ms: u64,
    inner: Mutex<Inner>,
}

#[derive(Clone)]
struct Current {
    registry: Arc<Registry>,
    id: u64,
    cancel: Arc<AtomicBool>,
}

thread_local!(static STACK: RefCell<Vec<Current>> = const { RefCell::new(Vec::new()) });

fn current() -> Option<Current> {
    STACK.with(|s| s.borrow().last().cloned())
}

/// Report how far the current thread's task is. Does nothing outside a task.
pub fn progress(done: u32, total: u32, note: &str) {
    if let Some(c) = current() {
        c.registry.edit(c.id, |t| {
            t.done = done;
            t.total = total;
            t.note = note.to_string();
        });
    }
}

/// Record that the current thread's task has dealt with one item. Does nothing outside a task.
pub fn step(id: &str, ok: bool) {
    if let Some(c) = current() {
        c.registry.edit(c.id, |t| t.steps.push(Step { id: id.to_string(), ok }));
    }
}

/// True once the person asked the current thread's task to stop.
pub fn cancelled() -> bool {
    current().is_some_and(|c| c.cancel.load(Ordering::SeqCst))
}

impl Registry {
    pub fn new(quiet_ms: u64) -> Arc<Self> {
        Arc::new(Self { quiet_ms, inner: Mutex::default() })
    }

    /// Called with each task as it ends, and how long it ran.
    pub fn on_finish(&self, f: impl Fn(&Task, u64) + Send + Sync + 'static) {
        lock(&self.inner).listeners.push(Arc::new(f));
    }

    /// Run `work` as a task on this thread. `summary` turns its result into the one line shown afterwards.
    pub fn run<T>(
        self: &Arc<Self>,
        spec: Spec,
        work: impl FnOnce() -> Result<T, String>,
        summary: impl FnOnce(&T) -> String,
    ) -> Result<T, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let id = self.start(spec, cancel.clone());
        STACK.with(|s| s.borrow_mut().push(Current { registry: self.clone(), id, cancel }));
        let guard = Guard { registry: self, id, open: true };
        let result = work();
        match &result {
            Ok(v) => guard.close(Status::Done, summary(v)),
            Err(e) => guard.close(Status::Failed, e.clone()),
        }
        result
    }

    /// Ask a running task to stop. The work decides when it is safe to.
    pub fn cancel(&self, id: u64) -> bool {
        let inner = lock(&self.inner);
        match inner.entries.iter().find(|e| e.task.id == id && e.task.status == Status::Running && e.task.cancellable) {
            Some(e) => {
                e.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    pub fn dismiss(&self, id: u64) {
        lock(&self.inner).entries.retain(|e| e.task.id != id || e.task.status == Status::Running);
    }

    pub fn clear_finished(&self) {
        lock(&self.inner).entries.retain(|e| e.task.status == Status::Running);
    }

    /// Running tasks first (oldest first), then finished ones (newest first).
    pub fn snapshot(&self) -> Vec<Task> {
        let inner = lock(&self.inner);
        let shown = |e: &&Entry| e.keep || e.since.elapsed().as_millis() as u64 >= self.quiet_ms;
        let mut out: Vec<Task> =
            inner.entries.iter().filter(|e| e.task.status == Status::Running).filter(shown).map(|e| e.task.clone()).collect();
        let mut ended: Vec<Task> = inner.entries.iter().filter(|e| e.task.status != Status::Running).map(|e| e.task.clone()).collect();
        ended.sort_by_key(|t| std::cmp::Reverse((t.ended_ms, t.id)));
        out.extend(ended);
        out
    }

    fn start(&self, spec: Spec, cancel: Arc<AtomicBool>) -> u64 {
        let mut inner = lock(&self.inner);
        inner.next += 1;
        let id = inner.next;
        let task = Task {
            id,
            key: spec.key,
            title: spec.title,
            route: spec.route,
            status: Status::Running,
            note: String::new(),
            done: 0,
            total: 0,
            steps: Vec::new(),
            started_ms: now_ms(),
            ended_ms: None,
            cancellable: spec.cancellable,
        };
        inner.entries.push(Entry { task, keep: spec.keep, since: Instant::now(), cancel });
        id
    }

    fn edit(&self, id: u64, f: impl FnOnce(&mut Task)) {
        if let Some(e) = lock(&self.inner).entries.iter_mut().find(|e| e.task.id == id) {
            f(&mut e.task);
        }
    }

    fn finish(&self, id: u64, status: Status, note: String) {
        let (task, ran, listeners) = {
            let mut inner = lock(&self.inner);
            let Some(i) = inner.entries.iter().position(|e| e.task.id == id) else { return };
            let e = &mut inner.entries[i];
            let ran = e.since.elapsed().as_millis() as u64;
            e.task.status = if e.cancel.load(Ordering::SeqCst) { Status::Cancelled } else { status };
            e.task.note = note;
            e.task.ended_ms = Some(now_ms());
            let (task, keep) = (e.task.clone(), e.keep);
            if task.status == Status::Done && !keep && ran < self.quiet_ms {
                inner.entries.remove(i);
                return;
            }
            // Only the latest outcome of the same work is worth keeping.
            inner.entries.retain(|e| e.task.id == id || e.task.status == Status::Running || e.task.key != task.key);
            let finished = inner.entries.iter().filter(|e| e.task.status != Status::Running).count();
            for _ in KEEP_FINISHED..finished {
                let oldest = inner
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.task.status != Status::Running)
                    .min_by_key(|(_, e)| (e.task.ended_ms, e.task.id))
                    .map(|(i, _)| i);
                if let Some(i) = oldest {
                    inner.entries.remove(i);
                }
            }
            (task, ran, inner.listeners.clone())
        };
        // Outside the lock, so a listener may read the list.
        for f in listeners {
            f(&task, ran);
        }
    }
}

/// Closes the task even when the work panics.
struct Guard<'a> {
    registry: &'a Arc<Registry>,
    id: u64,
    open: bool,
}

impl Guard<'_> {
    fn close(mut self, status: Status, note: String) {
        self.open = false;
        self.registry.finish(self.id, status, note);
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        STACK.with(|s| {
            s.borrow_mut().pop();
        });
        if self.open {
            self.registry.finish(self.id, Status::Failed, "Stopped unexpectedly.".into());
        }
    }
}

struct Slot<T> {
    value: Mutex<Option<Option<T>>>,
    ready: Condvar,
}

/// One run per key at a time. Callers that arrive while it runs get the same result.
pub struct Flights<T: Clone> {
    slots: Mutex<HashMap<String, Arc<Slot<T>>>>,
}

impl<T: Clone> Default for Flights<T> {
    fn default() -> Self {
        Self { slots: Mutex::default() }
    }
}

impl<T: Clone> Flights<T> {
    pub fn join(&self, key: &str, work: impl FnOnce() -> T) -> T {
        let (slot, leader) = {
            let mut slots = lock(&self.slots);
            match slots.get(key) {
                Some(s) => (s.clone(), false),
                None => {
                    let s = Arc::new(Slot { value: Mutex::new(None), ready: Condvar::new() });
                    slots.insert(key.to_string(), s.clone());
                    (s, true)
                }
            }
        };
        if !leader {
            let mut value = lock(&slot.value);
            while value.is_none() {
                value = slot.ready.wait(value).unwrap_or_else(|e| e.into_inner());
            }
            // The first caller panicked: do the work after all.
            return match value.as_ref().and_then(Clone::clone) {
                Some(v) => v,
                None => {
                    drop(value);
                    work()
                }
            };
        }
        let landing = Landing { flights: self, key, slot: &slot };
        let out = work();
        *lock(&slot.value) = Some(Some(out.clone()));
        drop(landing);
        out
    }
}

/// Frees the key and wakes the waiters, also when the work panics.
struct Landing<'a, T: Clone> {
    flights: &'a Flights<T>,
    key: &'a str,
    slot: &'a Slot<T>,
}

impl<T: Clone> Drop for Landing<'_, T> {
    fn drop(&mut self) {
        lock(&self.flights.slots).remove(self.key);
        let mut value = lock(&self.slot.value);
        if value.is_none() {
            *value = Some(None);
        }
        self.slot.ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn spec(key: &str) -> Spec {
        Spec { key: key.into(), title: key.into(), route: "cleanup/clean".into(), cancellable: true, keep: true }
    }

    #[test]
    fn a_task_is_visible_while_it_runs_and_keeps_its_outcome() {
        let r = Registry::new(0);
        let seen = r.clone();
        let out = r.run(
            spec("scan"),
            move || {
                progress(2, 5, "reading");
                let t = &seen.snapshot()[0];
                assert_eq!((t.status, t.done, t.total, t.note.as_str()), (Status::Running, 2, 5, "reading"));
                Ok::<_, String>(7)
            },
            |n| format!("{n} items"),
        );
        assert_eq!(out, Ok(7));
        let t = &r.snapshot()[0];
        assert_eq!((t.status, t.note.as_str()), (Status::Done, "7 items"));
    }

    #[test]
    fn quick_work_stays_out_of_the_list_but_failures_do_not() {
        let r = Registry::new(60_000);
        let quick = Spec { keep: false, ..spec("read") };
        r.run(quick.clone(), || Ok(()), |_| String::new()).unwrap();
        assert!(r.snapshot().is_empty());
        let _ = r.run(quick, || Err::<(), _>("no access".to_string()), |_| String::new());
        assert_eq!(r.snapshot()[0].status, Status::Failed);
        assert_eq!(r.snapshot()[0].note, "no access");
    }

    #[test]
    fn a_rerun_replaces_the_last_outcome_and_the_list_is_capped() {
        let r = Registry::new(0);
        for _ in 0..3 {
            r.run(spec("same"), || Ok(()), |_| String::new()).unwrap();
        }
        assert_eq!(r.snapshot().len(), 1);
        for i in 0..40 {
            r.run(spec(&format!("k{i}")), || Ok(()), |_| String::new()).unwrap();
        }
        assert_eq!(r.snapshot().len(), KEEP_FINISHED);
        assert_eq!(r.snapshot()[0].key, "k39");
        r.clear_finished();
        assert!(r.snapshot().is_empty());
    }

    #[test]
    fn cancel_reaches_the_working_thread() {
        let r = Registry::new(0);
        let (tx, rx) = mpsc::channel();
        let other = r.clone();
        let worker = thread::spawn(move || {
            other.run(
                spec("long"),
                || {
                    tx.send(()).unwrap();
                    while !cancelled() {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Ok(())
                },
                |_| String::new(),
            )
        });
        rx.recv().unwrap();
        assert!(r.cancel(r.snapshot()[0].id));
        worker.join().unwrap().unwrap();
        assert_eq!(r.snapshot()[0].status, Status::Cancelled);
        assert!(!cancelled());
    }

    #[test]
    fn steps_are_kept_in_order_with_how_they_went() {
        let r = Registry::new(0);
        r.run(
            spec("clean"),
            || {
                step("a", true);
                step("b", false);
                Ok(())
            },
            |_| String::new(),
        )
        .unwrap();
        let steps: Vec<(String, bool)> = r.snapshot()[0].steps.iter().map(|s| (s.id.clone(), s.ok)).collect();
        assert_eq!(steps, [("a".to_string(), true), ("b".to_string(), false)]);
    }

    #[test]
    fn a_panic_marks_the_task_failed() {
        let r = Registry::new(0);
        let other = r.clone();
        let joined = thread::spawn(move || other.run(spec("boom"), || -> Result<(), String> { panic!("boom") }, |_| String::new())).join();
        assert!(joined.is_err());
        assert_eq!(r.snapshot()[0].status, Status::Failed);
    }

    #[test]
    fn listeners_hear_how_it_ended() {
        let r = Registry::new(0);
        let (tx, rx) = mpsc::channel();
        r.on_finish(move |t, _| tx.send((t.title.clone(), t.status)).unwrap());
        r.run(spec("scan"), || Ok(()), |_| String::new()).unwrap();
        assert_eq!(rx.try_recv().unwrap(), ("scan".to_string(), Status::Done));
    }

    #[test]
    fn a_second_caller_shares_the_first_run() {
        let flights = Arc::new(Flights::<usize>::default());
        let runs = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        let (f, n) = (flights.clone(), runs.clone());
        let first = thread::spawn(move || {
            f.join("map", || {
                tx.send(()).unwrap();
                thread::sleep(Duration::from_millis(100));
                n.fetch_add(1, Ordering::SeqCst) + 10
            })
        });
        rx.recv().unwrap();
        let second = flights.join("map", || runs.fetch_add(1, Ordering::SeqCst) + 10);
        assert_eq!((first.join().unwrap(), second), (10, 10));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        // Once landed, the next call runs again.
        assert_eq!(flights.join("map", || 99), 99);
    }
}
