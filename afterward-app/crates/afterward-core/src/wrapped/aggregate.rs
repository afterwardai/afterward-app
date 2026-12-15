//! The arithmetic of a month. Takes what was read and touches nothing on disk.
use crate::disk::log::CleanRecord;
use crate::insights::usage::{Agent, UsageRow};
use crate::traces::index::Session;
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What one session did, beyond its token rows.
#[derive(Debug, Clone, Default)]
pub struct SessionFacts {
    pub project: String,
    pub last: DateTime<Utc>,
    /// Stretches of activity as [start, end] in seconds since 1970.
    pub spans: Vec<[i64; 2]>,
    pub prompts: Vec<PromptFacts>,
    pub tools: HashMap<String, u32>,
    pub tool_calls: u32,
    pub tool_errors: u32,
    pub compactions: u32,
    /// Prompt size at the first model reply. Zero when the log does not say.
    pub start_context: u64,
    pub peak_context: u64,
    /// Characters of tool output, by tool.
    pub result_chars: HashMap<String, u64>,
}

#[derive(Debug, Clone, Default)]
pub struct PromptFacts {
    pub at: DateTime<Utc>,
    pub text: String,
    pub seconds: f64,
}

impl From<&Session> for SessionFacts {
    fn from(s: &Session) -> Self {
        let sum = &s.sum;
        SessionFacts {
            project: s.project(),
            last: s.last(),
            spans: sum.spans.clone(),
            prompts: sum.prompts.iter().map(|p| PromptFacts { at: p.at, text: p.text.clone(), seconds: p.seconds }).collect(),
            tools: sum.tools.clone(),
            tool_calls: sum.tool_calls,
            tool_errors: sum.tool_errors,
            compactions: sum.compactions,
            start_context: sum.context.first().copied().unwrap_or(0),
            peak_context: sum.peak_context,
            result_chars: HashMap::new(),
        }
    }
}

pub struct Input {
    pub rows: Vec<UsageRow>,
    pub sessions: Vec<SessionFacts>,
    pub cleanups: Vec<CleanRecord>,
    pub today: NaiveDate,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Month {
    /// "2026-11"
    pub month: String,
    pub sessions: usize,
    pub prompts: usize,
    pub active_days: usize,
    /// Time agents were working, pauses over five minutes left out. Estimate.
    pub agent_seconds: f64,
    /// Tokens, money (at list prices) and working time for each day of the month, the 1st first.
    pub days: Vec<DayTotals>,
    /// Working seconds by local hour of the day.
    pub hours: Vec<f64>,
    pub tokens: Tokens,
    /// Estimate, at public API list prices.
    pub cost: f64,
    /// What cache reads saved against fresh input. Estimate.
    pub cache_saved: f64,
    pub agents: Vec<Share>,
    pub models: Vec<Share>,
    pub projects: Vec<Share>,
    pub tools: Vec<ToolUse>,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub longest_run: Option<Run>,
    pub context: Context,
    pub cleanup: Cleanup,
    /// First day any log still on this Mac speaks of.
    pub logs_from: Option<String>,
    /// Last day the totals were worked out from logs.
    pub counted_through: String,
    /// The current month, still being added to.
    pub in_progress: bool,
    /// Some of the month is missing: logs start late, or were deleted before the month was counted in full.
    pub partial: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DayTotals {
    pub tokens: u64,
    pub cost: f64,
    pub seconds: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}
impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Share {
    pub name: String,
    pub sessions: usize,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ToolUse {
    pub name: String,
    pub calls: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Run {
    pub seconds: f64,
    pub date: String,
    pub project: String,
    /// Never written to disk.
    pub prompt: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Context {
    /// Median prompt size at a session's first reply.
    pub start_tokens: u64,
    pub peak_tokens: u64,
    pub compactions: u64,
    /// The tool whose output was the most text, and its share of all tool output (0 to 1).
    pub heaviest_tool: String,
    pub heaviest_share: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cleanup {
    pub bytes: u64,
    pub runs: usize,
    pub items: usize,
    pub best_day: String,
    pub best_day_bytes: u64,
    /// What was cleared, largest first.
    pub kinds: Vec<Kind>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Kind {
    pub name: String,
    pub bytes: u64,
}

pub fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// First and last day of a "2026-11" month.
pub fn month_bounds(key: &str) -> Option<(NaiveDate, NaiveDate)> {
    let first = NaiveDate::parse_from_str(&format!("{key}-01"), "%Y-%m-%d").ok()?;
    let last = first.checked_add_months(chrono::Months::new(1))?.pred_opt()?;
    Some((first, last))
}

fn local(secs: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(secs, 0).map(|t| t.with_timezone(&Local))
}

#[derive(Default)]
struct Acc {
    m: Month,
    sessions: HashSet<(Agent, String)>,
    active: HashSet<NaiveDate>,
    agents: HashMap<String, ShareAcc>,
    models: HashMap<String, ShareAcc>,
    projects: HashMap<String, ShareAcc>,
    tools: HashMap<String, u64>,
    results: HashMap<String, u64>,
    starts: Vec<u64>,
    cleanup_days: BTreeMap<NaiveDate, u64>,
    kinds: HashMap<String, u64>,
}

#[derive(Default)]
struct ShareAcc {
    sessions: HashSet<(Agent, String)>,
    tokens: u64,
    cost: f64,
}

fn add(map: &mut HashMap<String, ShareAcc>, name: &str, r: &UsageRow) {
    let s = map.entry(name.to_string()).or_default();
    s.sessions.insert((r.agent, r.session.clone()));
    s.tokens += r.tokens();
    s.cost += r.cost();
}

fn shares(map: HashMap<String, ShareAcc>) -> Vec<Share> {
    let mut v: Vec<Share> =
        map.into_iter().map(|(name, s)| Share { name, sessions: s.sessions.len(), tokens: s.tokens, cost: s.cost }).collect();
    v.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
    v
}

fn acc(all: &mut BTreeMap<String, Acc>, day: NaiveDate) -> &mut Acc {
    let a = all.entry(month_key(day)).or_default();
    if a.m.days.is_empty() {
        let (first, last) = month_bounds(&month_key(day)).unwrap_or((day, day));
        a.m.days = vec![DayTotals::default(); (last - first).num_days() as usize + 1];
        a.m.hours = vec![0.0; 24];
    }
    a
}

/// Every month the input says anything about.
pub fn aggregate(input: &Input) -> Vec<Month> {
    let mut all: BTreeMap<String, Acc> = BTreeMap::new();
    let mut earliest: Option<NaiveDate> = None;
    let mut seen = |d: NaiveDate| earliest = Some(earliest.map_or(d, |e| e.min(d)));

    // A session that steps into other folders is still work on one project: the one most of its tokens went to.
    let mut by_session: HashMap<(Agent, &str), HashMap<&str, u64>> = HashMap::new();
    for r in &input.rows {
        *by_session.entry((r.agent, &r.session)).or_default().entry(&r.project).or_default() += r.tokens();
    }
    let home: HashMap<(Agent, &str), &str> = by_session
        .into_iter()
        .filter_map(|(k, v)| Some((k, v.into_iter().max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(x.0)))?.0)))
        .collect();

    for r in input.rows.iter().filter(|r| r.day <= input.today && r.tokens() > 0) {
        seen(r.day);
        let a = acc(&mut all, r.day);
        let cost = r.cost();
        a.sessions.insert((r.agent, r.session.clone()));
        a.active.insert(r.day);
        let d = &mut a.m.days[r.day.day0() as usize];
        d.tokens += r.tokens();
        d.cost += cost;
        a.m.tokens.input += r.input;
        a.m.tokens.output += r.output;
        a.m.tokens.cache_read += r.cache_read;
        a.m.tokens.cache_write += r.cache_write;
        a.m.cost += cost;
        a.m.cache_saved += r.cache_saved();
        add(&mut a.agents, r.agent.name(), r);
        add(&mut a.models, &crate::insights::model_name(&r.model), r);
        add(&mut a.projects, home.get(&(r.agent, r.session.as_str())).copied().unwrap_or(&r.project), r);
    }

    for s in &input.sessions {
        for &[start, end] in &s.spans {
            // Split at each hour, so a stretch over midnight lands on both days.
            let mut at = start;
            while at < end {
                let Some(t) = local(at) else { break };
                let next = end.min(at + 3600 - i64::from(t.minute() * 60 + t.second()));
                let day = t.date_naive();
                if day <= input.today {
                    seen(day);
                    let a = acc(&mut all, day);
                    let secs = (next - at) as f64;
                    a.active.insert(day);
                    a.m.agent_seconds += secs;
                    a.m.days[day.day0() as usize].seconds += secs;
                    a.m.hours[t.hour() as usize] += secs;
                }
                at = next.max(at + 1);
            }
        }
        for p in &s.prompts {
            let day = p.at.with_timezone(&Local).date_naive();
            if day > input.today {
                continue;
            }
            let a = acc(&mut all, day);
            a.m.prompts += 1;
            if p.seconds > a.m.longest_run.as_ref().map_or(0.0, |r| r.seconds) {
                a.m.longest_run = Some(Run {
                    seconds: p.seconds,
                    date: day.to_string(),
                    project: s.project.clone(),
                    prompt: crate::insights::trace::clean_prompt(&p.text).chars().take(160).collect(),
                });
            }
        }
        // Tool and context counts are kept per session, so they belong to the month it ended in.
        let day = s.last.with_timezone(&Local).date_naive();
        if day > input.today || (s.tool_calls == 0 && s.peak_context == 0) {
            continue;
        }
        let a = acc(&mut all, day);
        a.m.tool_calls += u64::from(s.tool_calls);
        a.m.tool_errors += u64::from(s.tool_errors);
        for (k, v) in &s.tools {
            *a.tools.entry(k.clone()).or_default() += u64::from(*v);
        }
        for (k, v) in &s.result_chars {
            *a.results.entry(k.clone()).or_default() += v;
        }
        a.m.context.compactions += u64::from(s.compactions);
        a.m.context.peak_tokens = a.m.context.peak_tokens.max(s.peak_context);
        if s.start_context > 0 {
            a.starts.push(s.start_context);
        }
    }

    for r in &input.cleanups {
        let Some(day) = crate::base::time::parse_iso(&r.date).map(|d| d.with_timezone(&Local).date_naive()) else { continue };
        if day > input.today {
            continue;
        }
        let a = acc(&mut all, day);
        a.m.cleanup.bytes += r.bytes;
        a.m.cleanup.items += r.items;
        a.m.cleanup.runs += 1;
        *a.cleanup_days.entry(day).or_default() += r.bytes;
        *a.kinds.entry(r.kind.clone()).or_default() += r.bytes;
    }

    all.into_iter()
        .rev()
        .map(|(key, mut a)| {
            let mut m = a.m;
            m.sessions = a.sessions.len();
            m.active_days = a.active.len();
            m.agents = shares(a.agents);
            m.models = shares(a.models);
            m.projects = shares(a.projects);
            let mut tools: Vec<ToolUse> = a.tools.into_iter().map(|(name, calls)| ToolUse { name, calls }).collect();
            tools.sort_by(|x, y| y.calls.cmp(&x.calls).then_with(|| x.name.cmp(&y.name)));
            tools.truncate(6);
            m.tools = tools;
            let total: u64 = a.results.values().sum();
            if let Some((name, chars)) = a.results.iter().max_by(|x, y| x.1.cmp(y.1).then_with(|| y.0.cmp(x.0))) {
                m.context.heaviest_tool = name.clone();
                m.context.heaviest_share = *chars as f64 / total.max(1) as f64;
            }
            a.starts.sort_unstable();
            m.context.start_tokens = a.starts.get(a.starts.len() / 2).copied().unwrap_or(0);
            if let Some((day, bytes)) = a.cleanup_days.iter().max_by_key(|x| *x.1) {
                m.cleanup.best_day = day.to_string();
                m.cleanup.best_day_bytes = *bytes;
            }
            m.cleanup.kinds = a.kinds.into_iter().map(|(name, bytes)| Kind { name, bytes }).collect();
            m.cleanup.kinds.sort_by(|x, y| y.bytes.cmp(&x.bytes).then_with(|| x.name.cmp(&y.name)));
            m.month = key;
            m.logs_from = earliest.map(|d| d.to_string());
            m.counted_through = input.today.to_string();
            mark(&mut m, input.today);
            m
        })
        .collect()
}

/// Says whether a month is still running and whether any of it is missing.
pub fn mark(m: &mut Month, today: NaiveDate) {
    let Some((first, last)) = month_bounds(&m.month) else { return };
    m.in_progress = m.month == month_key(today);
    let date = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    let starts_late = m.logs_from.as_deref().and_then(date).is_some_and(|d| d > first);
    let stopped_early = !m.in_progress && date(&m.counted_through).is_some_and(|d| d < last);
    m.partial = starts_late || stopped_early;
}

#[cfg(test)]
mod tests;
