//! One search box over Traces: sessions, prompts, running agents and logged problems, found by any text they show or hold,
//! with typos allowed. Results are ranked by how well they match (exact, then prefix, then the start of a word, then anywhere,
//! then letters in order, then a word with a typo) and carry the matched character ranges so the window can mark them.
//!
//! The index is built from the summaries `index::load` already keeps, so no log is read again for a search, and it is kept
//! until the list of sessions changes. Running agents change by the second, so they are read apart, at most every few seconds.
use super::index::Session;
use super::{lists, live, recent::Recent};
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

// MARK: matching one word

/// How a query word met a piece of text, best last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Typo = 1,
    Subsequence = 2,
    Substring = 3,
    WordPrefix = 4,
    Prefix = 5,
    Exact = 6,
}

/// Where and how well a word matched. `ranges` are [start, end) in characters of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub tier: Tier,
    /// 0..=999: how good the match is within its tier.
    pub bonus: u32,
    pub ranges: Vec<[usize; 2]>,
}

/// A query word, or a piece of text to search, folded to lower case one character for one character, so a position in
/// the folded text is the same position in what is shown.
#[derive(Clone, Debug)]
pub struct Text {
    shown: Box<str>,
    low: Box<str>,
    ascii: bool,
    /// Which letters and digits occur, to rule texts out before looking at them.
    mask: u64,
    len: usize,
}

fn fold(c: char) -> char {
    if c.is_whitespace() {
        return ' ';
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

fn bit(c: char) -> u64 {
    let i = match c {
        'a'..='z' => c as u32 - 'a' as u32,
        '0'..='9' => 26 + c as u32 - '0' as u32,
        ' ' => 63,
        _ => 36 + (c as u32 % 27),
    };
    1 << i
}

impl Text {
    /// `s` on one line, runs of white space made one space, at most `cap` characters.
    pub fn new(s: &str, cap: usize) -> Text {
        let mut shown = String::with_capacity(s.len().min(cap * 2));
        let mut n = 0;
        for w in s.split_whitespace() {
            if n >= cap {
                break;
            }
            if n > 0 {
                shown.push(' ');
                n += 1;
            }
            for c in w.chars() {
                if n >= cap {
                    break;
                }
                shown.push(c);
                n += 1;
            }
        }
        let low: String = shown.chars().map(fold).collect();
        let mask = low.chars().fold(0, |m, c| m | bit(c));
        Text { ascii: low.is_ascii(), shown: shown.into(), low: low.into(), mask, len: n }
    }
    pub fn as_str(&self) -> &str {
        &self.shown
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Typos forgiven in a word of `m` characters: none under 3, one up to 5, two from 6.
fn typos_allowed(m: usize) -> usize {
    match m {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    }
}

/// The best way `term` occurs in `text`, if it does.
pub fn match_term(text: &Text, term: &Text) -> Option<Match> {
    if term.len == 0 || text.len == 0 {
        return None;
    }
    let missing = (term.mask & !text.mask).count_ones() as usize;
    let typos = typos_allowed(term.len);
    if missing > typos || term.len > text.len + typos {
        return None;
    }
    if text.ascii && term.ascii {
        find(text.low.as_bytes(), term.low.as_bytes(), missing == 0, typos)
    } else {
        let t: Vec<char> = text.low.chars().collect();
        let q: Vec<char> = term.low.chars().collect();
        find(&t, &q, missing == 0, typos)
    }
}

trait Unit: Copy + Eq {
    fn alnum(self) -> bool;
}
impl Unit for u8 {
    fn alnum(self) -> bool {
        self.is_ascii_alphanumeric()
    }
}
impl Unit for char {
    fn alnum(self) -> bool {
        self.is_alphanumeric()
    }
}

fn word_start<T: Unit>(t: &[T], i: usize) -> bool {
    i == 0 || (!t[i - 1].alnum() && t[i].alnum()) || (!t[i - 1].alnum() && !t[i].alnum())
}

/// Within-tier bonus that prefers matches near the start: 999 at the start, less further in.
fn early(pos: usize) -> u32 {
    999 - (pos.min(999) as u32)
}

fn find<T: Unit>(t: &[T], q: &[T], all_letters: bool, typos: usize) -> Option<Match> {
    let (n, m) = (t.len(), q.len());
    if all_letters && m <= n {
        if t == q {
            return Some(Match { tier: Tier::Exact, bonus: 999, ranges: vec![[0, m]] });
        }
        if t.starts_with(q) {
            // A shorter text is a closer match: "search" for "sea" beats "searching for".
            let bonus = (999 * m / n) as u32;
            return Some(Match { tier: Tier::Prefix, bonus, ranges: vec![[0, m]] });
        }
        let mut first = None;
        for i in 1..=n - m {
            if t[i..i + m] == *q {
                if word_start(t, i) {
                    return Some(Match { tier: Tier::WordPrefix, bonus: early(i), ranges: vec![[i, i + m]] });
                }
                first.get_or_insert(i);
            }
        }
        if let Some(i) = first {
            return Some(Match { tier: Tier::Substring, bonus: early(i), ranges: vec![[i, i + m]] });
        }
        if m >= 2 {
            if let Some(found) = subsequence(t, q) {
                return Some(found);
            }
        }
    }
    if typos > 0 {
        return typo(t, q, typos);
    }
    None
}

/// The letters of `q` in order in `t`, close together. Tries a few starting points and keeps the tightest, best placed one.
fn subsequence<T: Unit>(t: &[T], q: &[T]) -> Option<Match> {
    let (n, m) = (t.len(), q.len());
    let widest = m * 3 + 6;
    let mut best: Option<(u32, Vec<usize>)> = None;
    let mut tried = 0;
    let mut from = 0;
    while tried < 8 {
        let Some(s) = (from..n).find(|&i| t[i] == q[0]) else { break };
        tried += 1;
        from = s + 1;
        // Forward: where the earliest complete match from here ends.
        let mut j = 0;
        let mut end = None;
        for (i, c) in t.iter().enumerate().skip(s) {
            if *c == q[j] {
                j += 1;
                if j == m {
                    end = Some(i);
                    break;
                }
            }
        }
        let Some(end) = end else { break };
        // Backward from that end: the latest start, which makes the match as tight as it can be.
        let mut pos = vec![0; m];
        let mut j = m;
        let mut i = end + 1;
        while j > 0 {
            i -= 1;
            if t[i] == q[j - 1] {
                j -= 1;
                pos[j] = i;
            }
        }
        let span = pos[m - 1] - pos[0] + 1;
        if span > widest {
            continue;
        }
        let starts = pos.iter().filter(|&&p| word_start(t, p)).count() as i64;
        // Two or three letters scattered through a text match almost anything: only as initials ("pr", "pull request").
        if m <= 3 && starts < m as i64 {
            continue;
        }
        let joined = pos.windows(2).filter(|w| w[1] == w[0] + 1).count() as i64;
        let score = (500 + 70 * starts + 40 * joined - 6 * (span - m) as i64 - (pos[0].min(200) as i64) / 4).clamp(0, 999) as u32;
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, pos));
        }
    }
    let (bonus, pos) = best?;
    Some(Match { tier: Tier::Subsequence, bonus, ranges: runs(&pos) })
}

/// Positions in a row become one range.
fn runs(pos: &[usize]) -> Vec<[usize; 2]> {
    let mut out: Vec<[usize; 2]> = vec![];
    for &p in pos {
        match out.last_mut() {
            Some(r) if r[1] == p => r[1] = p + 1,
            _ => out.push([p, p + 1]),
        }
    }
    out
}

/// A word in `t` that `q` misspells: within `most` edits of the word, or of its start ("serch" finds "searching").
fn typo<T: Unit>(t: &[T], q: &[T], most: usize) -> Option<Match> {
    let m = q.len();
    let mut best: Option<(usize, usize, usize)> = None; // (edits, start, length)
    let mut i = 0;
    while i < t.len() {
        if !t[i].alnum() {
            i += 1;
            continue;
        }
        let s = i;
        while i < t.len() && t[i].alnum() {
            i += 1;
        }
        let word = &t[s..i];
        // As long as the query first, so "cafe" marks all of "café" and not "caf".
        let mut lengths: Vec<usize> = (m.saturating_sub(1).max(1)..=(m + 1).min(word.len())).collect();
        lengths.sort_by_key(|k| k.abs_diff(m));
        for k in lengths {
            let d = edits(q, &word[..k], most);
            // Two typos only when the first letter is right, or the matches get loose.
            if d > 0 && d <= most && (d < 2 || word[0] == q[0]) && best.is_none_or(|b| d < b.0) {
                best = Some((d, s, k));
            }
        }
        if best.is_some_and(|b| b.0 == 1) {
            break;
        }
    }
    let (d, s, k) = best?;
    let bonus = (999 - 300 * d as u32).saturating_sub(s.min(300) as u32);
    Some(Match { tier: Tier::Typo, bonus, ranges: vec![[s, s + k]] })
}

/// Edits (insert, delete, change, swap two neighbours) between `a` and `b`, or `most + 1` once it is known to be more.
fn edits<T: Unit>(a: &[T], b: &[T], most: usize) -> usize {
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > most {
        return most + 1;
    }
    let mut prev2 = vec![0usize; m + 1];
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut cur = vec![0usize; m + 1];
    for i in 1..=n {
        cur[0] = i;
        let mut low = cur[0];
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(prev2[j - 2] + 1);
            }
            cur[j] = v;
            low = low.min(v);
        }
        if low > most {
            return most + 1;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[m]
}

// MARK: documents

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Session,
    Prompt,
    Live,
    Log,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Session => "Sessions",
            Kind::Prompt => "Prompts",
            Kind::Live => "Running now",
            Kind::Log => "Logs",
        }
    }
}

/// Where a result leads: a page of Traces and what to open on it.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Open {
    pub page: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// One searchable piece of a document. `weight` (0..=99) says how much a match here counts against the same match elsewhere.
#[derive(Clone, Debug)]
pub struct Field {
    pub label: &'static str,
    pub weight: u32,
    pub text: Text,
}

/// One thing a search can find. The first field is its title.
#[derive(Clone, Debug)]
pub struct Doc {
    pub kind: Kind,
    pub id: String,
    pub subtitle: String,
    pub at: Option<DateTime<Utc>>,
    pub open: Open,
    pub fields: Vec<Field>,
}

const LONG: usize = 1500;
const SHORT: usize = 300;
/// Steps kept per session: the last ones, each different.
const STEPS: usize = 60;
const FILES: usize = 40;

struct Fields {
    list: Vec<Field>,
    seen: HashSet<String>,
}

impl Fields {
    fn new() -> Fields {
        Fields { list: vec![], seen: HashSet::new() }
    }
    /// Adds the text unless it is empty or already there.
    fn add(&mut self, label: &'static str, weight: u32, s: &str, cap: usize) -> &mut Self {
        let text = Text::new(s, cap);
        if !text.is_empty() && self.seen.insert(text.low.to_string()) {
            self.list.push(Field { label, weight, text });
        }
        self
    }
    /// The title always comes first, even when it is empty.
    fn title(s: &str, cap: usize) -> Fields {
        let text = Text::new(s, cap);
        let mut f = Fields::new();
        f.seen.insert(text.low.to_string());
        f.list.push(Field { label: "Title", weight: 90, text });
        f
    }
}

fn join(parts: &[&str]) -> String {
    parts.iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

pub fn session_doc(s: &Session) -> Doc {
    let sum = &s.sum;
    let mut f = Fields::title(&s.title(), LONG);
    f.add("Project", 70, &s.project(), SHORT)
        .add("Branch", 70, &sum.branch, SHORT)
        .add("Folder", 50, &sum.cwd, SHORT)
        .add("Agent", 40, s.agent(), SHORT)
        .add("Reply", 50, &sum.last_text, LONG);
    for st in sum.steps.iter().rev().filter(|st| st.kind != "prompt") {
        if f.list.len() >= STEPS {
            break;
        }
        let label = if st.kind == "text" { "Reply" } else { "Step" };
        f.add(label, 55, &st.title, SHORT).add(label, 55, &st.detail, SHORT);
    }
    let mut files: Vec<(&String, &u32)> = sum.files.iter().collect();
    files.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (p, _) in files.into_iter().take(FILES) {
        f.add("File", 60, p, SHORT);
    }
    let mut tools: Vec<&String> = sum.tools.keys().collect();
    tools.sort();
    for t in tools {
        f.add("Tool", 55, t, SHORT);
    }
    Doc {
        kind: Kind::Session,
        id: s.id().to_string(),
        subtitle: join(&[s.agent(), &s.project(), &sum.branch]),
        at: sum.last,
        open: Open { page: "history", session: Some(s.id().to_string()), problem: None },
        fields: f.list,
    }
}

fn prompt_docs(s: &Session) -> impl Iterator<Item = Doc> + '_ {
    let project = s.project();
    let title = s.title();
    s.sum.prompts.iter().enumerate().map(move |(i, p)| {
        let mut f = Fields::title(&p.text, LONG);
        f.list[0].label = "Prompt";
        f.list[0].weight = 85;
        f.add("Project", 70, &project, SHORT).add("Session", 40, &title, SHORT);
        Doc {
            kind: Kind::Prompt,
            id: format!("{}#{i}", s.id()),
            subtitle: join(&[&project, &title]),
            at: Some(p.at),
            open: Open { page: "history", session: Some(s.id().to_string()), problem: None },
            fields: f.list,
        }
    })
}

fn log_docs(all: &[Session]) -> Vec<Doc> {
    let lines = lists::all_lines(all);
    let refs: Vec<&lists::LogLine> = lines.iter().collect();
    lists::group(&refs)
        .into_iter()
        .map(|g| {
            let mut f = Fields::title(&g.title, SHORT);
            f.add("Error", 75, &g.why, LONG);
            for l in &g.recent {
                f.add("Message", 65, &l.message, SHORT).add("Tool", 55, &l.tool, SHORT).add("Command", 60, &l.what, SHORT);
            }
            for p in &g.projects {
                f.add("Project", 70, p, SHORT);
            }
            let level = match g.level.as_str() {
                "error" => "Error",
                "warn" => "Declined",
                _ => "Note",
            };
            let times = format!("{} {}", g.count, if g.count == 1 { "time" } else { "times" });
            Doc {
                kind: Kind::Log,
                id: g.key.clone(),
                subtitle: join(&[level, &times, g.projects.first().map(String::as_str).unwrap_or("")]),
                at: Some(g.last),
                open: Open { page: "logs", session: None, problem: Some(g.key.clone()) },
                fields: f.list,
            }
        })
        .collect()
}

pub fn live_doc(a: &live::Agent) -> Doc {
    let name = a.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| if a.name.is_empty() { a.kind.clone() } else { a.name.clone() });
    let mut f = Fields::title(&name, LONG);
    f.add("Project", 70, &a.project, SHORT).add("Agent", 40, &a.kind, SHORT).add("Folder", 50, a.cwd.as_deref().unwrap_or(""), SHORT);
    if let Some(g) = &a.git {
        f.add("Branch", 70, &g.branch, SHORT);
    }
    if let Some(x) = &a.activity {
        f.add("Step", 60, &x.doing, SHORT)
            .add("Step", 60, &x.target, SHORT)
            .add("Question", 70, x.ask.as_deref().unwrap_or(""), LONG)
            .add("Prompt", 75, x.prompt.as_deref().unwrap_or(""), LONG)
            .add("Reply", 50, x.reply.as_deref().unwrap_or(""), LONG);
        for st in &x.recent {
            f.add("Step", 55, &st.title, SHORT).add("Step", 55, &st.target, SHORT);
        }
    }
    f.add("Command", 45, &a.command, SHORT);
    let state = match a.state {
        live::State::Working => "Working",
        live::State::NeedsInput => "Waiting for you",
        live::State::Idle => "Idle",
        live::State::Unknown => "Running",
    };
    Doc {
        kind: Kind::Live,
        id: a.pid.to_string(),
        subtitle: join(&[state, &a.kind, &a.project]),
        at: a.last_event,
        open: match &a.session_file {
            Some(file) => Open { page: "history", session: Some(file.clone()), problem: None },
            None => Open { page: "live", session: None, problem: None },
        },
        fields: f.list,
    }
}

/// Everything found in the session logs, ready to search.
pub struct Index {
    pub docs: Vec<Doc>,
}

impl Index {
    pub fn build(all: &[Session]) -> Index {
        let mut docs: Vec<Doc> = all.par_iter().map(session_doc).collect();
        let prompts: Vec<Doc> = all.par_iter().filter(|s| super::index::read_in_full(s.agent())).flat_map_iter(prompt_docs).collect();
        docs.extend(prompts);
        docs.extend(log_docs(all));
        Index { docs }
    }
}

/// The index for this list of sessions: built once, and again only when the list is read anew.
fn index_for(all: &Arc<Vec<Session>>) -> Arc<Index> {
    // The list is held with its index, so its address cannot be reused by a newer list while the pair is kept.
    type Held = Option<(Arc<Vec<Session>>, Arc<Index>)>;
    static HELD: Mutex<Held> = Mutex::new(None);
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((list, idx)) = held.as_ref() {
        if Arc::ptr_eq(list, all) {
            return idx.clone();
        }
    }
    let idx = Arc::new(Index::build(all));
    *held = Some((all.clone(), idx.clone()));
    idx
}

fn live_docs() -> Arc<Vec<Doc>> {
    static LIVE: LazyLock<Recent<Vec<Doc>>> = LazyLock::new(|| Recent::new(Duration::from_secs(3), Duration::from_secs(30)));
    LIVE.get(|| {
        let mut agents = live::agents(&live::process_table());
        live::attach_git(&mut agents);
        agents.iter().filter(|a| !a.is_mcp).map(live_doc).collect()
    })
}

// MARK: the query

pub struct Query {
    words: Vec<Text>,
    /// The whole query when it has more than one word, to find it as written.
    phrase: Option<Text>,
}

impl Query {
    pub fn new(q: &str) -> Query {
        let mut seen = HashSet::new();
        let words: Vec<Text> = q.split_whitespace().map(|w| Text::new(w, 64)).filter(|w| seen.insert(w.low.to_string())).take(8).collect();
        let phrase = (words.len() > 1).then(|| Text::new(q, 200));
        Query { words, phrase }
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// How a document matched: its score and, for each field that matched, the ranges to mark.
#[derive(Debug)]
pub struct Found {
    pub score: u64,
    pub tier: Tier,
    /// The best field other than the title, if a word was found there.
    pub field: Option<usize>,
    pub marks: Vec<(usize, Vec<[usize; 2]>)>,
}

/// Fields weighted this much or more name the thing (title, prompt, project, branch): only there does an exact or prefix match
/// rank as one.
const NAMES: u32 = 70;

fn rank(tier: Tier, weight: u32, bonus: u32) -> u64 {
    tier as u64 * 100_000 + weight as u64 * 1000 + bonus as u64
}

/// Every word must be found somewhere in the document. A one-letter word only counts at the start of a word.
pub fn match_doc(doc: &Doc, q: &Query) -> Option<Found> {
    let mut score = 0u64;
    let mut worst = Tier::Exact;
    let mut marks: Vec<(usize, Vec<[usize; 2]>)> = vec![];
    let mut add = |i: usize, r: &[[usize; 2]]| match marks.iter_mut().find(|m| m.0 == i) {
        Some(m) => m.1.extend_from_slice(r),
        None => marks.push((i, r.to_vec())),
    };
    let mut best_field: Option<(u64, usize)> = None;
    for w in &q.words {
        let mut best: Option<(u64, usize, Match)> = None;
        for (i, f) in doc.fields.iter().enumerate() {
            let Some(mut m) = match_term(&f.text, w) else { continue };
            // A whole step or tool name equal to the word says less than the word in a title or project name.
            if f.weight < NAMES && m.tier > Tier::WordPrefix {
                m.tier = Tier::WordPrefix;
            }
            if w.len == 1 && m.tier < Tier::WordPrefix {
                continue;
            }
            let r = rank(m.tier, f.weight, m.bonus);
            if best.as_ref().is_none_or(|b| r > b.0) {
                best = Some((r, i, m));
            }
        }
        let (r, i, m) = best?;
        score += r;
        worst = worst.min(m.tier);
        add(i, &m.ranges);
        if i > 0 && best_field.is_none_or(|b| r > b.0) {
            best_field = Some((r, i));
        }
    }
    // The words side by side, as typed, count once more.
    if let Some(p) = &q.phrase {
        let hit = doc
            .fields
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some((i, f, match_term(&f.text, p)?)))
            .filter(|x| x.2.tier >= Tier::Substring)
            .max_by_key(|x| rank(x.2.tier, x.1.weight, x.2.bonus));
        if let Some((i, f, m)) = hit {
            score += rank(m.tier, f.weight, m.bonus);
            add(i, &m.ranges);
        }
    }
    for m in marks.iter_mut() {
        m.1 = merge(std::mem::take(&mut m.1));
    }
    Some(Found { score, tier: worst, field: best_field.map(|b| b.1), marks })
}

fn merge(mut r: Vec<[usize; 2]>) -> Vec<[usize; 2]> {
    r.sort();
    let mut out: Vec<[usize; 2]> = vec![];
    for x in r {
        match out.last_mut() {
            Some(l) if x[0] <= l[1] => l[1] = l[1].max(x[1]),
            _ => out.push(x),
        }
    }
    out
}

/// A window of `width` characters around the first marked range, with the ranges moved to match. "…" marks a cut.
pub fn excerpt(text: &str, ranges: &[[usize; 2]], width: usize) -> (String, Vec<[usize; 2]>) {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    if n <= width {
        return (text.to_string(), ranges.to_vec());
    }
    let first = ranges.first().map_or(0, |r| r[0]);
    let mut start = if first > width / 3 { first - width / 4 } else { 0 };
    // Start at a word when one begins close by.
    if start > 0 {
        if let Some(sp) = (start..first).take(16).find(|&i| chars[i] == ' ') {
            start = sp + 1;
        }
    }
    let end = (start + width).min(n);
    let lead = usize::from(start > 0);
    let mut s: String = if start > 0 { "…".into() } else { String::new() };
    s.extend(&chars[start..end]);
    if end < n {
        s.push('…');
    }
    let moved = ranges
        .iter()
        .filter(|r| r[1] > start && r[0] < end)
        .map(|r| [r[0].max(start) - start + lead, r[1].min(end) - start + lead])
        .collect();
    (s, moved)
}

// MARK: answering

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Args {
    pub query: String,
    /// Results per kind, 6 when not given.
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub title_ranges: Vec<[usize; 2]>,
    pub subtitle: String,
    /// What the other matched text is ("Branch", "Step", "Error"), with the text and its marks.
    pub field: Option<&'static str>,
    pub snippet: Option<String>,
    pub snippet_ranges: Vec<[usize; 2]>,
    pub at: Option<DateTime<Utc>>,
    pub tier: Tier,
    pub score: u64,
    pub open: Open,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub kind: Kind,
    pub label: &'static str,
    pub total: usize,
    pub hits: Vec<Hit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Results {
    pub query: String,
    pub total: usize,
    pub took_ms: f64,
    pub groups: Vec<Group>,
}

fn hit(doc: &Doc, f: &Found) -> Hit {
    let marks_of = |i: usize| f.marks.iter().find(|m| m.0 == i).map(|m| m.1.clone()).unwrap_or_default();
    let (title, title_ranges) = excerpt(doc.fields[0].text.as_str(), &marks_of(0), 160);
    let (field, snippet, snippet_ranges) = match f.field {
        Some(i) => {
            let (s, r) = excerpt(doc.fields[i].text.as_str(), &marks_of(i), 120);
            (Some(doc.fields[i].label), Some(s), r)
        }
        None => (None, None, vec![]),
    };
    Hit {
        kind: doc.kind,
        id: doc.id.clone(),
        title,
        title_ranges,
        subtitle: doc.subtitle.clone(),
        field,
        snippet,
        snippet_ranges,
        at: doc.at,
        tier: f.tier,
        score: f.score,
        open: doc.open.clone(),
    }
}

/// Searches `docs`, best first in each kind, kinds ordered by their best result.
pub fn search<'a>(docs: impl IntoParallelIterator<Item = &'a Doc>, q: &str, limit: usize) -> Results {
    let t0 = Instant::now();
    let query = Query::new(q);
    if query.is_empty() {
        return Results { query: q.to_string(), total: 0, took_ms: 0.0, groups: vec![] };
    }
    let mut found: Vec<(&Doc, Found)> = docs.into_par_iter().filter_map(|d| Some((d, match_doc(d, &query)?))).collect();
    found.sort_by(|a, b| b.1.score.cmp(&a.1.score).then(b.0.at.cmp(&a.0.at)).then(a.0.id.cmp(&b.0.id)));
    let limit = if limit == 0 { 6 } else { limit.min(50) };
    let mut groups: Vec<Group> = vec![];
    for (d, f) in &found {
        let g = match groups.iter_mut().position(|g| g.kind == d.kind) {
            Some(i) => &mut groups[i],
            None => {
                groups.push(Group { kind: d.kind, label: d.kind.label(), total: 0, hits: vec![] });
                groups.last_mut().unwrap()
            }
        };
        g.total += 1;
        if g.hits.len() < limit {
            g.hits.push(hit(d, f));
        }
    }
    Results { query: q.to_string(), total: found.len(), took_ms: t0.elapsed().as_secs_f64() * 1000.0, groups }
}

/// `traces.search`: the session index and the running agents together.
pub fn run(all: &Arc<Vec<Session>>, a: &Args) -> Results {
    if a.query.trim().is_empty() {
        return Results { query: a.query.clone(), total: 0, took_ms: 0.0, groups: vec![] };
    }
    let idx = index_for(all);
    let live = live_docs();
    search(idx.docs.par_iter().chain(live.par_iter()), &a.query, a.limit)
}

#[cfg(test)]
mod tests {
    use super::super::parse::{Event, Prompt, Step, Summary};
    use super::*;

    fn m(text: &str, q: &str) -> Option<Match> {
        match_term(&Text::new(text, 2000), &Text::new(q, 64))
    }
    fn tier(text: &str, q: &str) -> Option<Tier> {
        m(text, q).map(|x| x.tier)
    }
    fn marked(text: &str, q: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        m(text, q).unwrap().ranges.iter().map(|r| chars[r[0]..r[1]].iter().collect()).collect()
    }

    #[test]
    fn each_kind_of_match_has_its_tier() {
        assert_eq!(tier("Search", "search"), Some(Tier::Exact));
        assert_eq!(tier("Search faster", "sear"), Some(Tier::Prefix));
        assert_eq!(tier("Make search faster", "sear"), Some(Tier::WordPrefix));
        assert_eq!(tier("src/research.rs", "search"), Some(Tier::Substring));
        assert_eq!(tier("traces search box", "trsb"), Some(Tier::Subsequence));
        assert_eq!(tier("Make search faster", "saerch"), Some(Tier::Typo));
        assert_eq!(tier("Make search faster", "zebra"), None);
        // A left-out letter still has the rest in order, which ranks above a typo.
        assert_eq!(tier("Make search faster", "serch"), Some(Tier::Subsequence));
    }

    #[test]
    fn tiers_rank_exact_then_prefix_then_word_then_anywhere_then_in_order_then_typo() {
        let order = [Tier::Exact, Tier::Prefix, Tier::WordPrefix, Tier::Substring, Tier::Subsequence, Tier::Typo];
        assert!(order.windows(2).all(|w| w[0] > w[1]));
        // The worst match of a better tier still beats the best of a worse one.
        let worst_prefix = rank(Tier::Prefix, 0, 0);
        let best_word = rank(Tier::WordPrefix, 99, 999);
        assert!(worst_prefix > best_word);
    }

    #[test]
    fn marks_the_matched_characters() {
        assert_eq!(marked("Make search faster", "sear"), ["sear"]);
        assert_eq!(marked("traces search box", "trsb"), ["tr", "s", "b"]);
        assert_eq!(marked("Make search faster", "saerch"), ["search"]);
        assert_eq!(marked("cargo test --workspace", "cargo test"), ["cargo test"]);
    }

    #[test]
    fn typos_are_forgiven_by_word_length() {
        assert_eq!(tier("the billing webhook", "wenhook"), Some(Tier::Typo));
        assert_eq!(tier("the billing webhook", "wbehook"), Some(Tier::Typo), "two letters swapped is one edit");
        assert_eq!(tier("the billing webhook", "bilign"), Some(Tier::Typo), "two edits in a six letter word");
        assert_eq!(tier("the cat", "cut"), Some(Tier::Typo), "one edit in three letters");
        assert_eq!(tier("the cat", "cu"), None, "no typos under three letters");
        assert_eq!(tier("the billing webhook", "xillinh"), None, "two edits need the first letter right");
        assert_eq!(tier("the billing webhook", "billimg"), Some(Tier::Typo));
    }

    #[test]
    fn short_words_match_letters_in_order_only_as_initials() {
        assert_eq!(tier("open a pull request", "pr"), Some(Tier::Subsequence));
        assert_eq!(marked("open a pull request", "pr"), ["p", "r"]);
        assert_eq!(tier("api-server", "pr"), None);
        assert_eq!(tier("Upgrade dependencies", "pr"), None);
    }

    #[test]
    fn letters_far_apart_are_not_a_match() {
        let long = format!("a{}b{}c", " x".repeat(30), " y".repeat(30));
        assert_eq!(tier(&long, "abc"), None);
    }

    #[test]
    fn prefers_a_tight_match_at_word_starts() {
        let a = m("open trace view", "otrv").unwrap();
        let b = m("hot trace view", "otrv").unwrap();
        assert!(a.bonus > b.bonus, "{} vs {}", a.bonus, b.bonus);
    }

    #[test]
    fn positions_are_characters_not_bytes() {
        assert_eq!(marked("Ünïcode café crème", "creme"), ["crème"]);
        let r = m("Ünïcode café", "cafe").unwrap();
        assert_eq!(r.tier, Tier::Typo);
        assert_eq!(r.ranges, vec![[8, 12]]);
        assert_eq!(tier("ÜBER uns", "über"), Some(Tier::Prefix));
    }

    #[test]
    fn whitespace_is_one_space() {
        let t = Text::new("  fix\n\tthe   tests ", 100);
        assert_eq!(t.as_str(), "fix the tests");
        assert_eq!(tier("fix\nthe tests", "the tests"), Some(Tier::WordPrefix));
    }

    #[test]
    fn edit_distance() {
        let e = |a: &str, b: &str| edits(a.as_bytes(), b.as_bytes(), 3);
        assert_eq!(e("search", "search"), 0);
        assert_eq!(e("serch", "search"), 1);
        assert_eq!(e("saerch", "search"), 1);
        assert_eq!(e("abc", "xyz"), 3);
        assert_eq!(edits(b"abcdefgh", b"zzzzzzzz", 2), 3, "stops once past the limit");
    }

    #[test]
    fn excerpt_keeps_the_match_in_view() {
        let text = format!("{} needle {}", "hay ".repeat(60), "straw ".repeat(40));
        let at = text.find("needle").unwrap();
        let (s, r) = excerpt(&text, &[[at, at + 6]], 80);
        assert!(s.starts_with('…') && s.ends_with('…'));
        let chars: Vec<char> = s.chars().collect();
        assert_eq!(chars[r[0][0]..r[0][1]].iter().collect::<String>(), "needle");
        assert_eq!(excerpt("short", &[[0, 2]], 80), ("short".to_string(), vec![[0, 2]]));
    }

    fn session(file: &str, title: &str, cwd: &str, branch: &str) -> Session {
        let now = Utc::now();
        let mut sum = Summary {
            file: file.into(),
            agent: "Claude".into(),
            session_id: file.into(),
            cwd: cwd.into(),
            branch: branch.into(),
            title: title.into(),
            first: Some(now),
            last: Some(now),
            last_text: "All tests pass now.".into(),
            ..Default::default()
        };
        sum.prompts.push(Prompt { at: now, text: format!("{title}, please"), ..Default::default() });
        sum.steps.push(Step {
            at: now,
            kind: "tool".into(),
            title: "Run cargo test".into(),
            detail: "cargo test -p billing".into(),
            ..Default::default()
        });
        sum.files.insert("/src/webhook/retry.rs".into(), 3);
        sum.tools.insert("Bash".into(), 4);
        sum.events.push(Event {
            id: "-1".into(),
            at: now,
            level: "error".into(),
            message: "Bash failed: cargo test".into(),
            tool: "Bash".into(),
            what: "cargo test".into(),
            why: "error[E0599]: no method named `backoff` found".into(),
        });
        Session { sum: Arc::new(sum), side_cost: 0.0 }
    }

    fn sample() -> Vec<Session> {
        vec![
            session("/l/a.jsonl", "Add retry with backoff to the billing webhook", "/code/api-server", "fix/retry"),
            session("/l/b.jsonl", "Make search faster", "/code/web-app", "main"),
            session("/l/c.jsonl", "Search", "/code/docs-site", "feat/search"),
        ]
    }

    fn titles(r: &Results, kind: Kind) -> Vec<String> {
        r.groups.iter().find(|g| g.kind == kind).map(|g| g.hits.iter().map(|h| h.title.clone()).collect()).unwrap_or_default()
    }

    #[test]
    fn index_finds_sessions_prompts_and_logs_by_what_they_hold() {
        let all = sample();
        let idx = Index::build(&all);
        let kinds: HashSet<Kind> = idx.docs.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, HashSet::from([Kind::Session, Kind::Prompt, Kind::Log]));
        // by branch
        let r = search(&idx.docs, "fix/retry", 6);
        assert_eq!(titles(&r, Kind::Session), ["Add retry with backoff to the billing webhook"]);
        let h = &r.groups.iter().find(|g| g.kind == Kind::Session).unwrap().hits[0];
        assert_eq!(h.field, Some("Branch"));
        assert_eq!(h.open, Open { page: "history", session: Some("/l/a.jsonl".into()), problem: None });
        // by a file the session touched, and by folder
        assert!(!titles(&search(&idx.docs, "retry.rs", 6), Kind::Session).is_empty());
        assert_eq!(titles(&search(&idx.docs, "docs-site", 6), Kind::Session), ["Search"]);
        // a prompt by its text, with a typo
        let r = search(&idx.docs, "biling webhok", 6);
        assert_eq!(titles(&r, Kind::Prompt), ["Add retry with backoff to the billing webhook, please"]);
        // the logged problem by its error text, opening the problem
        let r = search(&idx.docs, "E0599", 6);
        let g = r.groups.iter().find(|g| g.kind == Kind::Log).unwrap();
        assert_eq!(g.hits[0].field, Some("Error"));
        assert_eq!(g.hits[0].open.page, "logs");
        assert!(g.hits[0].open.problem.is_some());
    }

    #[test]
    fn every_word_must_match() {
        let idx = Index::build(&sample());
        assert_eq!(titles(&search(&idx.docs, "search web-app", 6), Kind::Session), ["Make search faster"]);
        assert!(search(&idx.docs, "search zzzz", 6).groups.is_empty());
    }

    #[test]
    fn results_are_ranked_exact_first() {
        let idx = Index::build(&sample());
        let r = search(&idx.docs, "search", 6);
        let s = titles(&r, Kind::Session);
        assert_eq!(s[0], "Search", "exact title first");
        assert_eq!(s[1], "Make search faster", "then a word in the title");
        let tiers: Vec<Tier> = r.groups.iter().find(|g| g.kind == Kind::Session).unwrap().hits.iter().map(|h| h.tier).collect();
        assert!(tiers.windows(2).all(|w| w[0] >= w[1]), "{tiers:?}");
        // The title marks are the word itself.
        let h = &r.groups.iter().find(|g| g.kind == Kind::Session).unwrap().hits[1];
        assert_eq!(h.title_ranges, vec![[5, 11]]);
    }

    #[test]
    fn a_word_in_a_title_beats_a_step_named_exactly_that() {
        let doc = |id: &str, fields: Vec<Field>| Doc {
            kind: Kind::Session,
            id: id.into(),
            subtitle: String::new(),
            at: None,
            open: Open::default(),
            fields,
        };
        let f = |label: &'static str, weight: u32, s: &str| Field { label, weight, text: Text::new(s, 100) };
        let docs = vec![
            doc("step", vec![f("Title", 90, "Set up the app"), f("Step", 55, "Search")]),
            doc("title", vec![f("Title", 90, "Make search faster")]),
        ];
        let r = search(&docs, "search", 6);
        assert_eq!(r.groups[0].hits.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), ["title", "step"]);
    }

    #[test]
    fn a_phrase_as_typed_beats_the_same_words_apart() {
        let docs = vec![
            Doc {
                kind: Kind::Session,
                id: "a".into(),
                subtitle: String::new(),
                at: None,
                open: Open::default(),
                fields: vec![Field { label: "Title", weight: 90, text: Text::new("tests fix the", 100) }],
            },
            Doc {
                kind: Kind::Session,
                id: "b".into(),
                subtitle: String::new(),
                at: None,
                open: Open::default(),
                fields: vec![Field { label: "Title", weight: 90, text: Text::new("now fix the tests", 100) }],
            },
        ];
        let r = search(&docs, "fix the tests", 6);
        assert_eq!(r.groups[0].hits[0].id, "b");
    }

    #[test]
    fn groups_are_capped_and_counted() {
        let all: Vec<Session> = (0..20).map(|i| session(&format!("/l/{i}.jsonl"), &format!("Session {i}"), "/code/app", "main")).collect();
        let idx = Index::build(&all);
        let r = search(&idx.docs, "session", 5);
        let g = r.groups.iter().find(|g| g.kind == Kind::Session).unwrap();
        assert_eq!((g.total, g.hits.len()), (20, 5));
        assert!(search(&idx.docs, "   ", 5).groups.is_empty());
    }

    #[test]
    fn the_index_is_kept_until_the_sessions_change() {
        let a = Arc::new(sample());
        let one = index_for(&a);
        assert!(Arc::ptr_eq(&one, &index_for(&a)));
        let b = Arc::new(sample());
        assert!(!Arc::ptr_eq(&one, &index_for(&b)));
    }

    #[test]
    fn live_agents_are_found_by_what_they_are_doing() {
        let a = live::Agent {
            pid: 42,
            ppid: 1,
            kind: "Claude".into(),
            is_mcp: false,
            elapsed: 10.0,
            cpu: 0.0,
            rss: 0,
            cwd: Some("/code/api-server".into()),
            project: "api-server".into(),
            command: "claude".into(),
            busy_children: false,
            state: live::State::Working,
            title: Some("Port the exporter".into()),
            cost: None,
            session_file: Some("/l/live.jsonl".into()),
            last_event: None,
            orphaned: false,
            git: None,
            memory: vec![],
            name: String::new(),
            activity: Some(live::Activity {
                doing: "Edit exporter.rs".into(),
                kind: "edit",
                target: "src/exporter.rs".into(),
                ..Default::default()
            }),
        };
        let docs = vec![live_doc(&a)];
        let r = search(&docs, "exporter.rs", 6);
        assert_eq!(r.groups[0].kind, Kind::Live);
        assert_eq!(r.groups[0].hits[0].open.session.as_deref(), Some("/l/live.jsonl"));
    }

    #[test]
    fn thousands_of_sessions_search_quickly() {
        let all: Vec<Session> = (0..3000)
            .map(|i| session(&format!("/l/{i}.jsonl"), &format!("Task number {i} in the backlog"), &format!("/code/p{}", i % 40), "main"))
            .collect();
        let idx = Index::build(&all);
        let t = Instant::now();
        for q in ["backlog", "bakclog", "tnb", "cargo test", "zzzz"] {
            search(&idx.docs, q, 6);
        }
        // Generous, for slow test machines; a debug build does this in well under a second.
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    }
}
