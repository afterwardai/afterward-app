//! What a session produced: pull requests, commits, pushes. Read from the session's own log, so work done by someone
//! else on the same branch is never credited to it. The only thing asked of the network is a pull request's state.
use crate::disk::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

const FILE: &str = "pr-states.json";
/// How long an open (or unanswered) pull request is believed before it is asked about again.
const ASK_AGAIN: i64 = 10 * 60;
/// One round asks about this many repositories, and about this many single pull requests their lists did not hold.
const REPOS: usize = 8;
const SINGLES: usize = 10;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PrRef {
    pub number: u64,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Made {
    pub prs: Vec<PrRef>,
    pub commits: u32,
    /// Something was pushed after the last commit.
    pub pushed: bool,
}

fn runs(command: &str, verb: &str) -> bool {
    static R: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?m)(?:^|[;&|(]\s*)git(?:-vault\s+run)?(?:\s+-[cC]\s+\S+)*\s+(commit|push)(?:\s|$)").unwrap());
    R.captures_iter(command).any(|c| &c[1] == verb)
}

/// One finished tool call. `command` is the shell command, when the tool was a shell.
pub fn note(made: &mut Made, line: &Value, command: Option<&str>, ok: bool) {
    let op = line.pointer("/toolUseResult/gitOperation");
    if let Some(pr) = op.and_then(|o| o.get("pr")).filter(|p| p.get("action").and_then(Value::as_str) == Some("created")) {
        if let (Some(number), Some(url)) = (pr.get("number").and_then(Value::as_u64), pr.get("url").and_then(Value::as_str)) {
            if !made.prs.iter().any(|p| p.url == url) {
                made.prs.push(PrRef { number, url: url.to_string() })
            }
        }
    }
    if !ok {
        return;
    }
    let said = |verb: &str| op.is_some_and(|o| o.get(verb).is_some()) || command.is_some_and(|c| runs(c, verb));
    if said("commit") {
        made.commits += 1;
        made.pushed = false
    }
    if said("push") {
        made.pushed = true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    /// "OPEN", "MERGED", "CLOSED", or empty when GitHub would not say.
    pub state: String,
    pub at: i64,
}

pub type States = BTreeMap<String, State>;

pub fn states() -> States {
    util::load(FILE).unwrap_or_default()
}

fn stale(s: Option<&State>, now: i64) -> bool {
    s.is_none_or(|s| s.state != "MERGED" && s.state != "CLOSED" && now - s.at >= ASK_AGAIN)
}

/// Apps opened from Finder do not get the shell's PATH.
fn gh() -> &'static str {
    ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"].into_iter().find(|p| std::path::Path::new(p).exists()).unwrap_or("gh")
}

fn ask(url: &str) -> String {
    // Only a GitHub address is ever handed to `gh`.
    if !url.starts_with("https://github.com/") {
        return String::new();
    }
    let (code, out) = util::run_out_timeout(gh(), &["pr", "view", url, "--json", "state", "--jq", ".state"], None, 8);
    if code == 0 {
        out.trim().to_string()
    } else {
        String::new()
    }
}

/// "owner/name" from a pull request's address.
fn repo(url: &str) -> Option<String> {
    let mut parts = url.strip_prefix("https://github.com/")?.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (parts.next() == Some("pull")).then(|| format!("{owner}/{name}"))
}

/// The newest pull requests of a repository in one request.
fn list(repo: &str) -> HashMap<String, String> {
    let (code, out) =
        util::run_out_timeout(gh(), &["pr", "list", "--repo", repo, "--state", "all", "--limit", "300", "--json", "url,state"], None, 20);
    let rows: Vec<Value> = if code == 0 { serde_json::from_str(&out).unwrap_or_default() } else { vec![] };
    rows.iter().filter_map(|r| Some((r.get("url")?.as_str()?.to_string(), r.get("state")?.as_str()?.to_string()))).collect()
}

fn update(
    all: &mut States,
    urls: &[String],
    now: i64,
    list: impl Fn(&str) -> HashMap<String, String>,
    view: impl Fn(&str) -> String,
) -> bool {
    let mut seen = HashSet::new();
    let mut by_repo: Vec<(String, Vec<&str>)> = vec![];
    // In the order given, so what is on screen is asked about first.
    for url in urls.iter().filter(|u| seen.insert(u.as_str()) && stale(all.get(u.as_str()), now)) {
        let Some(r) = repo(url) else { continue };
        match by_repo.iter_mut().find(|x| x.0 == r) {
            Some(x) => x.1.push(url),
            None => by_repo.push((r, vec![url])),
        }
    }
    let mut singles = 0;
    let changed = !by_repo.is_empty();
    for (name, due) in by_repo.into_iter().take(REPOS) {
        let listed = if due.len() > 1 { list(&name) } else { HashMap::new() };
        for url in due {
            let answer = match listed.get(url) {
                Some(s) => s.clone(),
                None if singles < SINGLES => {
                    singles += 1;
                    view(url)
                }
                None => continue,
            };
            // A failed question does not erase what was known.
            let state = if answer.is_empty() { all.get(url).map(|s| s.state.clone()).unwrap_or_default() } else { answer };
            all.insert(url.to_string(), State { state, at: now });
        }
    }
    changed
}

static ASKING: Mutex<()> = Mutex::new(());

/// Bring the states of these pull requests up to date. Slow: it talks to GitHub.
fn refresh(urls: &[String]) -> States {
    let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = states();
    if update(&mut all, urls, chrono::Utc::now().timestamp(), list, ask) {
        util::save(FILE, &all)
    }
    all
}

/// The same, without making the caller wait. One round at a time.
pub fn refresh_later(urls: Vec<String>) {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::SeqCst;
    if cfg!(test) || urls.is_empty() || BUSY.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(|| refresh(&urls));
        BUSY.store(false, SeqCst);
    });
}

#[derive(Debug, Clone, Serialize)]
pub struct Pr {
    pub number: u64,
    pub url: String,
    pub state: String,
}

pub fn with_states(made: &Made, states: &States) -> Vec<Pr> {
    made.prs
        .iter()
        .map(|p| Pr { number: p.number, url: p.url.clone(), state: states.get(&p.url).map(|s| s.state.clone()).unwrap_or_default() })
        .collect()
}

/// The one word for a finished session, and its colour. `edits` counts the agent's own edit tools.
pub fn label(made: &Made, states: &States, edits: u32) -> (String, &'static str) {
    let prs = with_states(made, states);
    let has = |s: &str| prs.iter().any(|p| p.state == s);
    let (text, tone) = if has("MERGED") {
        ("PR merged", "green")
    } else if has("OPEN") {
        ("PR open", "blue")
    } else if has("CLOSED") {
        ("PR closed", "amber")
    } else if !prs.is_empty() {
        ("PR opened", "blue")
    } else if made.commits > 0 && made.pushed {
        ("Pushed", "green")
    } else if made.commits > 0 {
        ("Committed", "gray")
    } else if edits > 0 {
        ("Not committed", "amber")
    } else {
        ("No edits", "gray")
    };
    (text.to_string(), tone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_real_commit_and_push_commands_count() {
        assert!(runs("git commit -m x", "commit"));
        assert!(runs("cd a && git -C ../b commit --amend", "commit"));
        assert!(runs("git-vault run commit --vault personal -m x", "commit"));
        assert!(runs("git add -A\ngit push origin HEAD", "push"));
        assert!(!runs("git log --grep commit", "commit"));
        assert!(!runs("git commit-graph write", "commit"));
        assert!(!runs("echo git push", "push"));
    }

    #[test]
    fn a_session_is_credited_with_what_it_did_in_order() {
        let mut m = Made::default();
        let none = json!({});
        note(&mut m, &none, Some("git commit -m a"), true);
        note(&mut m, &none, Some("git push"), true);
        assert_eq!(label(&m, &States::new(), 3).0, "Pushed");
        note(&mut m, &none, Some("git commit -m b"), true);
        assert_eq!(label(&m, &States::new(), 3).0, "Committed", "the newest commit is still local");
        note(&mut m, &none, Some("git push"), false);
        assert!(!m.pushed, "a failed push pushes nothing");
    }

    #[test]
    fn only_a_pull_request_it_opened_is_its_own() {
        let mut m = Made::default();
        let pr = |action: &str, n: u64| json!({ "toolUseResult": { "gitOperation": { "pr": { "action": action, "number": n, "url": format!("https://github.com/o/r/pull/{n}") } } } });
        note(&mut m, &pr("commented", 1), None, true);
        note(&mut m, &pr("created", 2), None, true);
        note(&mut m, &pr("created", 2), None, true);
        assert_eq!(m.prs.iter().map(|p| p.number).collect::<Vec<_>>(), [2]);
        let mut s = States::new();
        assert_eq!(label(&m, &s, 0).0, "PR opened", "GitHub has not been asked");
        s.insert(m.prs[0].url.clone(), State { state: "MERGED".into(), at: 0 });
        assert_eq!(label(&m, &s, 0), ("PR merged".to_string(), "green"));
    }

    #[test]
    fn settled_pull_requests_are_not_asked_about_again() {
        let s = |state: &str| State { state: state.into(), at: 0 };
        assert!(stale(None, 100));
        assert!(!stale(Some(&s("MERGED")), 10 * ASK_AGAIN));
        assert!(!stale(Some(&s("OPEN")), ASK_AGAIN - 1));
        assert!(stale(Some(&s("OPEN")), ASK_AGAIN));
    }

    #[test]
    fn a_repository_is_listed_once_and_only_strays_are_asked_singly() {
        let url = |r: &str, n: u32| format!("https://github.com/o/{r}/pull/{n}");
        let urls = vec![url("a", 1), url("a", 2), url("a", 3), url("b", 9), "https://example.com/pull/1".into()];
        let listed = std::cell::RefCell::new(vec![]);
        let mut all = States::new();
        update(
            &mut all,
            &urls,
            100,
            |r| {
                listed.borrow_mut().push(r.to_string());
                [(url("a", 1), "MERGED".to_string()), (url("a", 2), "OPEN".to_string())].into()
            },
            |u| if u.ends_with("/3") { "CLOSED".into() } else { String::new() },
        );
        assert_eq!(*listed.borrow(), ["o/a"], "one pull request alone is asked about directly");
        assert_eq!(
            urls.iter().map(|u| all.get(u).map_or("-", |s| s.state.as_str())).collect::<Vec<_>>(),
            ["MERGED", "OPEN", "CLOSED", "", "-"]
        );
    }

    #[test]
    fn edits_without_a_commit_say_so() {
        assert_eq!(label(&Made::default(), &States::new(), 2).0, "Not committed");
        assert_eq!(label(&Made::default(), &States::new(), 0).0, "No edits");
    }
}
