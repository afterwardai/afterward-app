use super::*;
use chrono::TimeZone;

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}
/// A moment given in local time, so the tests hold in any time zone.
fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().with_timezone(&Utc)
}
fn row(agent: Agent, on: &str, model: &str, project: &str, session: &str, tokens: u64) -> UsageRow {
    UsageRow::new(agent, day(on), model, project, session, tokens, 0, 0, 0)
}
fn input(rows: Vec<UsageRow>, sessions: Vec<SessionFacts>, cleanups: Vec<CleanRecord>) -> Input {
    Input { rows, sessions, cleanups, today: day("2026-12-15") }
}
fn of<'a>(months: &'a [Month], key: &str) -> &'a Month {
    months.iter().find(|m| m.month == key).unwrap()
}

#[test]
fn tokens_and_shares_are_split_by_month_newest_first() {
    let months = aggregate(&input(
        vec![
            row(Agent::Claude, "2026-11-01", "claude-sonnet-5-5", "api", "a", 1_000),
            row(Agent::Claude, "2026-11-30", "claude-sonnet-5-5", "api", "a", 2_000),
            row(Agent::Codex, "2026-11-30", "gpt-5", "web", "b", 500),
            row(Agent::Claude, "2026-12-02", "claude-sonnet-5-5", "api", "a", 40),
        ],
        vec![],
        vec![],
    ));
    assert_eq!(months.iter().map(|m| m.month.as_str()).collect::<Vec<_>>(), ["2026-12", "2026-11"]);
    let nov = of(&months, "2026-11");
    assert_eq!((nov.sessions, nov.active_days, nov.tokens.total(), nov.days.len()), (2, 2, 3_500, 30));
    assert_eq!(nov.days[29].tokens, 2_500);
    assert_eq!(nov.projects[0], Share { name: "api".into(), sessions: 1, tokens: 3_000, cost: nov.projects[0].cost });
    assert_eq!(nov.agents[1].name, "Codex");
    assert!(nov.cost > 0.0);
    assert!(!nov.in_progress && of(&months, "2026-12").in_progress);
}

#[test]
fn working_time_over_midnight_lands_on_both_months() {
    let start = at(2026, 11, 30, 23, 30).timestamp();
    let s = SessionFacts { spans: vec![[start, start + 3600]], last: at(2026, 12, 1, 0, 30), ..Default::default() };
    let months = aggregate(&input(vec![], vec![s], vec![]));
    let (nov, dec) = (of(&months, "2026-11"), of(&months, "2026-12"));
    assert_eq!((nov.agent_seconds, dec.agent_seconds), (1800.0, 1800.0));
    assert_eq!((nov.hours[23], dec.hours[0], dec.days[0].seconds), (1800.0, 1800.0, 1800.0));
}

#[test]
fn longest_run_tools_and_context() {
    let prompt = |d, text: &str, seconds| PromptFacts { at: at(2026, 11, d, 10, 0), text: text.into(), seconds };
    let a = SessionFacts {
        project: "api".into(),
        last: at(2026, 11, 3, 12, 0),
        prompts: vec![prompt(2, "short", 60.0), prompt(3, "long one", 900.0)],
        tools: [("Bash".to_string(), 9), ("Read".to_string(), 2)].into(),
        tool_calls: 11,
        tool_errors: 2,
        compactions: 1,
        start_context: 30_000,
        peak_context: 180_000,
        result_chars: [("Read".to_string(), 750), ("Bash".to_string(), 250)].into(),
        ..Default::default()
    };
    let b = SessionFacts { last: at(2026, 11, 4, 9, 0), start_context: 10_000, peak_context: 20_000, ..a.clone() };
    let months = aggregate(&input(vec![], vec![a, b], vec![]));
    let nov = of(&months, "2026-11");
    assert_eq!(nov.prompts, 4);
    let run = nov.longest_run.as_ref().unwrap();
    assert_eq!((run.seconds, run.prompt.as_str(), run.project.as_str()), (900.0, "long one", "api"));
    assert_eq!(nov.tools[0], ToolUse { name: "Bash".into(), calls: 18 });
    assert_eq!((nov.tool_calls, nov.tool_errors, nov.context.compactions), (22, 4, 2));
    assert_eq!((nov.context.start_tokens, nov.context.peak_tokens), (30_000, 180_000));
    assert_eq!((nov.context.heaviest_tool.as_str(), nov.context.heaviest_share), ("Read", 0.75));
}

#[test]
fn cleanup_alone_makes_a_month() {
    let rec = |d, bytes, kind: &str| CleanRecord { date: at(2026, 10, d, 12, 0).to_rfc3339(), bytes, items: 2, kind: kind.into() };
    let months = aggregate(&input(vec![], vec![], vec![rec(5, 10, "caches"), rec(5, 20, "workspaces"), rec(9, 25, "caches")]));
    let c = &of(&months, "2026-10").cleanup;
    assert_eq!((c.bytes, c.runs, c.items, c.best_day.as_str(), c.best_day_bytes), (55, 3, 6, "2026-10-05", 30));
    assert_eq!(c.kinds[0], Kind { name: "caches".into(), bytes: 35 });
}

#[test]
fn a_month_the_logs_start_in_the_middle_of_is_partial() {
    let months = aggregate(&input(
        vec![row(Agent::Claude, "2026-11-20", "m", "p", "a", 5), row(Agent::Claude, "2026-12-01", "m", "p", "a", 5)],
        vec![],
        vec![],
    ));
    assert!(of(&months, "2026-11").partial);
    assert!(!of(&months, "2026-12").partial);
}

#[test]
fn nothing_read_gives_no_months() {
    assert!(aggregate(&input(vec![], vec![], vec![])).is_empty());
}

#[test]
fn a_session_counts_toward_the_project_most_of_it_went_to() {
    let months = aggregate(&input(
        vec![row(Agent::Claude, "2026-11-01", "m", "api", "a", 900), row(Agent::Claude, "2026-11-01", "m", "scratch", "a", 100)],
        vec![],
        vec![],
    ));
    let projects = &of(&months, "2026-11").projects;
    assert_eq!((projects.len(), projects[0].name.as_str(), projects[0].tokens), (1, "api", 1_000));
}
