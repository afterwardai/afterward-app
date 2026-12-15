import { Loading } from "../../brand";
import { useEffect, useMemo, useState, useRef } from "react";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import { atLeast, Btn, Card, CardHead, Confirm, Drawer, Empty, HowToRemove, Page, Seg, StatStrip, Table, Tag, useLoad } from "../../kit";
import { Removal, type Run, dropRun, keepRun } from "../../removal";
import { Contribution, Stack } from "./charts";
import { CleanResult } from "./CleanResult";
import { sampleHistory, samplePlan, sampleScan, sampleSources } from "./samples";
import { TIERS, tierTitle, type Entry, type History, type Item, type Outcome, type Scan, type Source, type Sources, type Tier } from "./types";
import { Check, Notice, Pick, TierTag, useAction } from "./ui";
import { TrashCard } from "./Trash";
import { useParam } from "../../links";

type Go = (area: string, page?: string) => void;
type Mode = "review" | "agent" | "history";
const TIER_CLS: Record<Tier, string> = { rebuildable: "k0", on_remote: "k2", only_here: "k3" };

export function SmartScan({ go }: { go: Go }) {
  const [mode, setMode] = useState<Mode>("review");
  const [force, setForce] = useState(0);
  const forced = useRef(false); // true for the one read that "Scan again" asked for; other reloads take the core's scan
  const scan = useLoad(() => {
    const again = forced.current; forced.current = false;
    const read = call<Scan>("disk", "scan", { force: again }, sampleScan);
    return again ? atLeast(900, read) : read;
  }, [force]);
  const hist = useLoad(() => call<History>("disk", "history", { weeks: 26 }, sampleHistory));
  const [review, setReview] = useState<{ entries: string[]; buildOnly: string[]; title: string } | null>(null);
  const rescan = () => { forced.current = true; setForce((n) => n + 1); hist.reload(); };
  const [result, setResult] = useState<Outcome | null>(null);
  const s = scan.data;
  const [item, setItem] = useParam("item"); // a linked item is always shown under Review
  const needsLook = s ? s.items.filter((i) => i.tier === "only_here").reduce((a, i) => a + i.bytes, 0) : 0;
  if (result) return <CleanResult outcome={result} onDone={() => setResult(null)} />;
  return (
    <Page title="Smart scan" subtitle="Junk, developer clutter and agent data, sorted by what losing it would cost" state={scan}
      actions={<><Seg value={item ? "review" : mode} onChange={(m) => { setItem(null); setMode(m); }} options={[{ id: "review", label: "Review" }, { id: "agent", label: "Agent data" }, { id: "history", label: "History" }]} /><Btn icon="scan" busy={scan.loading} onClick={rescan}>{scan.loading ? "Scanning…" : "Scan again"}</Btn></>}>
      {(sc) => <>
        <StatStrip stats={[
          { label: "Safe to clear", value: bytes(sc.safe_bytes), note: "Rebuildable or on a remote" },
          { label: "Needs a look", value: bytes(needsLook), note: "Only here: nowhere else has it" },
          { label: "Reclaimed so far", value: hist.data ? bytes(hist.data.summary.total_bytes) : "…", note: hist.data ? `${hist.data.summary.runs} cleanups` : undefined },
          { label: "Scanned", value: ago(sc.scanned_at), note: sc.roots.slice(0, 2).join(", ") },
        ]} />
        {sc.warnings.map((w) => <Notice key={w} tone="warn">{w}</Notice>)}
        {(mode === "review" || item) && <Review sc={sc} updating={scan.loading} onReview={setReview} go={go} />}
        {mode === "review" && !item && <TrashCard onChanged={hist.reload} />}
        {mode === "agent" && !item && <AgentData go={go} onReview={setReview} onChanged={rescan} />}
        {mode === "history" && !item && <HistoryPane h={hist.data} reload={() => { hist.reload(); scan.reload(); }} />}
        <ReviewDrawer req={review} onClose={() => setReview(null)} onDone={rescan} onStale={scan.reload} onResult={setResult} />
      </>}
    </Page>
  );
}

// ---- Review and basket --------------------------------------------------------------------------------------------------

function Review({ sc, updating, onReview, go }: { sc: Scan; updating: boolean; onReview: (r: { entries: string[]; buildOnly: string[]; title: string }) => void; go: Go }) {
  const [off, setOff] = useState<Set<string>>(new Set());          // safe items the person unticked
  const [on, setOn] = useState<Set<string>>(new Set());            // "Only here" items chosen on purpose
  const [excluded, setExcluded] = useState<Set<string>>(new Set()); // entries unticked inside a ticked item
  const [buildOnly, setBuildOnly] = useState<Set<string>>(new Set());
  const [open, setOpen] = useParam("item");
  // Arriving from a link: bring the item into view once.
  useEffect(() => { document.querySelector(".items [aria-expanded=true]")?.scrollIntoView({ block: "center" }); }, []);
  const flip = (set: Set<string>, id: string, put: (s: Set<string>) => void) => { const n = new Set(set); n.has(id) ? n.delete(id) : n.add(id); put(n); };
  const ticked = (i: Item) => (i.tier === "only_here" ? on.has(i.id) : !off.has(i.id));
  const entries = (i: Item) => i.entries.filter((e) => !excluded.has(e.id));
  const cost = (e: Entry, i: Item) => (i.id === "build_folders" || buildOnly.has(e.id) ? e.artifact_bytes : e.bytes);
  const bytesOf = (i: Item) => (ticked(i) ? entries(i).reduce((a, e) => a + cost(e, i), 0) : 0);
  const picked = sc.items.filter((i) => ticked(i) && entries(i).length > 0);
  const total = picked.reduce((a, i) => a + bytesOf(i), 0);
  const count = picked.reduce((a, i) => a + entries(i).length, 0);
  const tierBytes = (t: Tier) => sc.items.filter((i) => i.tier === t).reduce((a, i) => a + i.bytes, 0);
  const basket = useMemo(() => ({ entries: picked.flatMap((i) => entries(i).map((e) => e.id)), buildOnly: [...buildOnly].filter((id) => picked.some((i) => entries(i).some((e) => e.id === id))) }), [picked, excluded, buildOnly]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!sc.items.length) return <Empty title="Nothing to clear">Afterward looked in your repo folders, tool caches and agent data and found nothing worth clearing. Add more folders to look in under Settings.</Empty>;
  return (
    <div className="split">
      <div className="stackcol">
        <Card pad>
          <Stack parts={TIERS.map((t) => ({ id: t.id, bytes: tierBytes(t.id), cls: `s ${TIER_CLS[t.id]}` }))} total={sc.total_bytes} label="What you could clear, by what losing it would cost" />
          <ul className="legend">{TIERS.map((t) => <li key={t.id}><i className={`sw-cat ${TIER_CLS[t.id]}`} /><b>{t.title}</b> <span className="faint">{bytes(tierBytes(t.id))} · {t.meaning}</span></li>)}</ul>
        </Card>
        {TIERS.map((t) => {
          const items = sc.items.filter((i) => i.tier === t.id);
          if (!items.length) return null;
          return (
            <Card key={t.id}>
              <div className="tier-head"><TierTag tier={t.id} /><b>{bytes(items.reduce((a, i) => a + i.bytes, 0))}</b>{t.id === "only_here" && <span className="faint">Not selected. Each one is saved as a snapshot first, and is deleted for good unless you choose the Trash.</span>}</div>
              <ul className="items">
                {items.map((i) => (
                  <li key={i.id} className={ticked(i) ? "picked" : ""}>
                    <div className="item-row">
                      <Check on={ticked(i)} label={`Add ${i.title} to the basket`} onChange={() => (i.tier === "only_here" ? flip(on, i.id, setOn) : flip(off, i.id, setOff))} />
                      <button className="item-main" aria-expanded={open === i.id} onClick={() => setOpen(open === i.id ? null : i.id)}>
                        <span className="grow"><b>{i.title}</b><small>{i.subtitle}</small></span>
                        <span className="regret dim">{i.regret}</span>
                        <span className="num">{bytes(ticked(i) ? bytesOf(i) : i.bytes)}</span>
                        <span className="faint last">{i.last_used ? ago(i.last_used) : ""}</span>
                        <span className="faint" aria-hidden>{open === i.id ? "⌄" : "›"}</span>
                      </button>
                    </div>
                    {open === i.id && <EntryList item={i} excluded={excluded} buildOnly={buildOnly} toggle={(id) => flip(excluded, id, setExcluded)} toggleBuild={(id) => flip(buildOnly, id, setBuildOnly)} cost={cost} />}
                  </li>))}
              </ul>
            </Card>);
        })}
      </div>
      <aside className="basket" aria-label="Basket">
        <Card pad>
          <div className="row-flex"><b className="grow">Basket</b><span className="faint">{count} item{count === 1 ? "" : "s"} · {bytes(total)}</span></div>
          <p className="dim small">Nothing is removed until you confirm. Safe items start ticked. What you clear is deleted for good unless you choose the Trash in the review.</p>
          {picked.length === 0 ? <p className="dim">Tick a row to add it.</p> : <ul className="plain">{picked.map((i) => <li key={i.id} className="row-flex"><span className="grow trunc">{i.title}</span><span className="num">{bytes(bytesOf(i))}</span></li>)}</ul>}
          <Btn primary icon="trash" disabled={!count || updating} onClick={() => onReview({ ...basket, title: "Review the basket" })}>{updating ? "Updating the list…" : `Review and clear ${count ? bytes(total) : ""}`}</Btn>
          <button className="link small" onClick={() => { setOff(new Set()); setOn(new Set()); setExcluded(new Set()); setBuildOnly(new Set()); }}>Reset to the safe items</button>
          <button className="link small" onClick={() => go("cleanup", "overview")}>See the storage map</button>
        </Card>
      </aside>
    </div>
  );
}

function EntryList({ item, excluded, buildOnly, toggle, toggleBuild, cost }: { item: Item; excluded: Set<string>; buildOnly: Set<string>; toggle: (id: string) => void; toggleBuild: (id: string) => void; cost: (e: Entry, i: Item) => number }) {
  const sorted = [...item.entries].sort((a, b) => cost(b, item) - cost(a, item));
  return (
    <ul className="entries">
      {sorted.map((e) => (
        <li key={e.id}>
          <Check on={!excluded.has(e.id)} label={`Include ${e.name}`} onChange={() => toggle(e.id)} />
          <div className="grow">
            <div className="row-flex"><b className="trunc">{e.name}</b>{e.branch && <span className="faint mono">{e.branch}</span>}{e.agent_running && <Tag tone="amber">Agent running</Tag>}</div>
            <small className="mono faint trunc" title={e.path}>{e.path}</small>
            {item.id === "build_folders" ? <small className="dim">{e.artifacts.map((a) => `${a.path.split("/").pop()} ${bytes(a.bytes)}`).join(" · ")}</small> : e.note && <small className="dim">{e.note}</small>}
            {e.proofs.length > 0 && <ul className="proofs">{e.proofs.map((p) => <li key={p.text} className={p.ok ? "ok" : "no"}><span aria-hidden>{p.ok ? "✓" : "!"}</span> <span className="sr">{p.ok ? "Good: " : "Check: "}</span>{p.text}</li>)}</ul>}
            {item.id !== "build_folders" && e.kind === "workspace" && e.artifact_bytes > 0 && <label className="small"><input type="checkbox" checked={buildOnly.has(e.id)} onChange={() => toggleBuild(e.id)} /> Only clear its build folders ({bytes(e.artifact_bytes)}), keep the workspace</label>}
          </div>
          <span className="num">{bytes(cost(e, item))}</span>
        </li>))}
    </ul>
  );
}

// ---- Review drawer: the exact dry run, then the confirm --------------------------------------------------------------

const EVERY_TIER: Tier[] = TIERS.map((t) => t.id);

export function ReviewDrawer({ req, onClose, onDone, onStale, onResult }: { req: { entries: string[]; buildOnly: string[]; title: string } | null; onClose: () => void; onDone: () => void; onStale: () => void; onResult?: (o: Outcome) => void }) {
  // Deleting for good is where every cleanup starts; the Trash is chosen again each time it is wanted.
  const [erase, setErase] = useState(true);
  const [tiers, setTiers] = useState<Tier[]>(EVERY_TIER);
  // Rows unticked here are left out: they are not sent, so they are neither moved nor deleted.
  const [skip, setSkip] = useState<Set<string>>(new Set());
  useEffect(() => { setErase(true); setTiers(EVERY_TIER); setSkip(new Set()); }, [req]);
  const permanent = erase ? tiers : [];
  const key = req ? req.entries.join("|") + "#" + req.buildOnly.join("|") + "#" + permanent.join("|") : "";
  const plan = useLoad(() => req ? call<Outcome>("disk", "clean", { entries: req.entries, build_only: req.buildOnly, permanent, confirm: false }, () => samplePlan(req.entries, false, permanent)) : Promise.resolve({ data: null as unknown as Outcome, sample: false }), [key]);
  const { error, act } = useAction();
  const [ask, setAsk] = useState(false);
  useEffect(() => setAsk(false), [key]);
  const [run, setRun] = useState<Run | null>(null);
  const [done, setDone] = useState<Outcome | null>(null);
  const moving = !!run && !done;
  // Closing while things move only hides the drawer; the work carries on, listed in the sidebar.
  const away = useRef(false);
  useEffect(() => { if (req) away.current = false; }, [req]);
  const close = () => { setAsk(false); if (moving) { away.current = true; onClose(); return; } if (done) { onDone(); if (done.removed > 0) onResult?.(done); } setRun(null); setDone(null); onClose(); };
  const p = plan.data?.plan;
  const every = p?.rows.filter((r) => !r.refused) ?? [], refused = p?.rows.filter((r) => r.refused && !r.gone) ?? [];
  // Gone rows mean the list behind this drawer is older than the core's scan, so read it again.
  const missing = p?.rows.filter((r) => r.gone).length ?? 0;
  useEffect(() => { if (missing) onStale(); }, [p]); // eslint-disable-line react-hooks/exhaustive-deps
  const ok = every.filter((r) => !skip.has(r.id));
  const tick = (id: string, on: boolean) => setSkip((cur) => { const n = new Set(cur); if (on) n.delete(id); else n.add(id); return n; });
  const entries = ok.map((r) => r.id), buildOnly = req ? req.buildOnly.filter((b) => entries.includes(b)) : [];
  const gone = ok.filter((r) => r.permanent), kept = ok.filter((r) => !r.permanent);
  const size = (rows: typeof ok) => bytes(rows.reduce((a, r) => a + r.bytes, 0));
  const items = (n: number) => `${n} item${n === 1 ? "" : "s"}`;
  const verb = !gone.length ? `Move ${size(ok)} to the Trash` : !kept.length ? `Delete ${size(ok)} permanently` : `Delete ${size(gone)}, trash ${size(kept)}`;
  const go = async () => {
    setAsk(false);
    const started: Run = { since: Date.now(), taskKey: "disk.clean", result: null,
      items: ok.map((r) => ({ id: r.id, name: r.name, detail: gone.length && kept.length ? `${whatGoes(r)}, ${r.permanent ? "deleted for good" : "to the Trash"}` : whatGoes(r), bytes: r.bytes })),
      skipped: refused.map((r) => ({ name: r.name, why: r.refused! })) };
    setRun(started); keepRun(started, !gone.length);
    const r = await act<Outcome>("clean", "disk", "clean", { entries, build_only: buildOnly, permanent, confirm: true }, () => samplePlan(entries, true, permanent));
    if (!r) { setRun(null); dropRun(started.taskKey); return; }
    // The core plans again before moving, so a row it refused this time did not move either.
    const why: Record<string, string> = {};
    for (const i of started.items) {
      const row = r.plan.rows.find((x) => x.id === i.id);
      if (!row || row.refused) why[i.id] = row?.refused ?? "It was not moved.";
    }
    for (const f of r.failures) why[f.id] = f.why;
    keepRun({ ...started, result: { why, freed: r.freed } }, !gone.length);
    if (away.current) { setRun(null); onDone(); return; }
    setDone(r);
    setRun({ ...started, result: { why, freed: r.freed } });
  };
  return (
    <Drawer open={!!req} onClose={close} title={run ? "Cleanup" : req?.title ?? ""}>
      {moving && <p className="faint">You can close this. Cleaning carries on and stays in the sidebar.</p>}
      {run ? <Removal run={run} trash={!gone.length}>{done && <>
        <p className="dim">{!gone.length ? "Empty the Trash to get the space back. To undo, open History and press Restore, or use Put Back in the Trash."
          : !kept.length ? "Deleted for good. The space is free now and there is nothing in the Trash to put back."
          : `${items(gone.length)} deleted for good. ${items(kept.length)} went to the Trash: empty it to get that space back, or put them back from there.`}</p>
        {done.snapshots.length > 0 && <Notice tone="ok">{done.snapshots.length} recovery snapshot{done.snapshots.length === 1 ? "" : "s"} saved. Find them under Automations, Saved snapshots.</Notice>}
        <div className="acts end"><Btn primary onClick={close}>{onResult && done.removed > 0 ? "See the result" : "Done"}</Btn></div>
      </>}</Removal>
      : plan.loading && !p ? <Loading compact label="Working out exactly what would move…" /> : plan.error ? <Notice tone="warn">{plan.error}</Notice> : p && <>
        <p className="dim">This is a dry run. Nothing has moved yet.</p>
        <div className="summary"><b className="fig">{size(ok)}</b><span className="dim">{ok.length} item{ok.length === 1 ? "" : "s"}{p.snapshots > 0 ? ` · ${p.snapshots} saved as a snapshot first` : ""}</span></div>
        <HowToRemove permanent={erase} onChange={setErase}>
          {erase && <div className="rm-which">
            <span className="dim">Delete for good:</span>
            {TIERS.map((t) => {
              const of = ok.filter((r) => r.tier === t.id);
              if (!of.length) return null;
              return <label key={t.id}><Check on={tiers.includes(t.id)} label={`Delete ${t.title} items permanently`} onChange={(v) => setTiers(v ? [...tiers, t.id] : tiers.filter((x) => x !== t.id))} /><TierTag tier={t.id} /><span className="grow dim">{items(of.length)}, {size(of)}</span></label>;
            })}
            <small className="faint">Anything unticked goes to the Trash.</small>
            {gone.some((r) => r.tier === "only_here") && <Notice tone="warn">Only here means no other copy exists. Workspaces with unsaved work get a snapshot first; anything else, such as old chat history, is lost.</Notice>}
            {gone.some((r) => r.tier === "on_remote") && <p className="dim small">What you pushed is still on the remote. Files git ignores, such as .env, are not.</p>}
          </div>}
        </HowToRemove>
        {every.length > 1 && <div className="acts"><span className="dim grow">{ok.length} of {every.length} ticked</span>
          <Btn onClick={() => setSkip(new Set())} disabled={!skip.size}>Tick all</Btn><Btn onClick={() => setSkip(new Set(every.map((r) => r.id)))} disabled={!ok.length}>Untick all</Btn></div>}
        <Table rows={every} rowKey={(r) => r.id} cols={[
          { id: "c", label: "", width: "32px", render: (r) => <Check on={!skip.has(r.id)} label={`Include ${r.name}`} onChange={(v) => tick(r.id, v)} /> },
          { id: "n", label: "What", render: (r) => <div className="cell"><b className="trunc">{r.name}</b><small className="faint trunc">{whatGoes(r)}{r.permanent && <span className="bad">, deleted for good</span>}</small>
            <details className="paths"><summary>Show paths</summary><ul className="plain">{(r.action === "clear" ? [r.path] : r.paths).slice(0, 50).map((p) => <li key={p} className="mono small">{p}</li>)}</ul></details></div> },
          { id: "t", label: "Trust", render: (r) => <TierTag tier={r.tier} /> },
          { id: "s", label: "Size", align: "right", render: (r) => <b>{bytes(r.bytes)}</b> },
        ]} />
        {missing > 0 && <p className="dim small">{items(missing)} on your list {missing === 1 ? "is" : "are"} no longer there to clear, so {missing === 1 ? "it was" : "they were"} left out. The list behind this has been updated.</p>}
        {refused.length > 0 && <Notice tone="warn"><b>{refused.length} will be skipped</b><ul className="plain">{refused.map((r) => <li key={r.id}>{r.name}: {r.refused}</li>)}</ul></Notice>}
        {error && <Notice tone="warn">{error}</Notice>}
        {/* The last step stays beside the list it is about, instead of covering it. */}
        <div className={"rm-bar" + (ask ? " ask" : "")} role={ask ? "alertdialog" : undefined} aria-label={ask ? `${verb}?` : undefined}>
          {ask ? <>
            <div className="grow"><b>{verb}?</b><small>{!gone.length ? `${items(ok.length)}. Space comes back when you empty the Trash.`
              : !kept.length ? `${items(gone.length)}. This cannot be undone.`
              : `${items(gone.length)} cannot be brought back. ${items(kept.length)} can, from the Trash.`}</small></div>
            <Btn onClick={() => setAsk(false)}>Cancel</Btn><Btn danger icon="trash" disabled={plan.loading} onClick={go}>{!gone.length ? "Move to the Trash" : "Delete permanently"}</Btn>
          </> : <>
            <span className="grow" /><Btn onClick={close}>Close</Btn><Btn danger icon="trash" disabled={!ok.length || plan.loading} onClick={() => setAsk(true)}>{verb}</Btn>
          </>}
        </div>
      </>}
    </Drawer>
  );
}

const whatGoes = (r: Outcome["plan"]["rows"][number]) =>
  r.action === "purge" ? `${r.paths.length} build folder${r.paths.length === 1 ? "" : "s"} inside` : r.action === "clear" ? "Contents only, the folder stays" : "The whole folder";

// ---- Agent data ----------------------------------------------------------------------------------------------------------

function AgentData({ go, onReview, onChanged }: { go: Go; onReview: (r: { entries: string[]; buildOnly: string[]; title: string }) => void; onChanged: () => void }) {
  const src = useLoad(() => call<Sources>("disk", "sources", null, sampleSources));
  const { busy, error, act } = useAction();
  const [plan, setPlan] = useState<{ s: Source; days: number; count: number; bytes: number; root: string } | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [forGood, setForGood] = useState(true);
  const ask = async (s: Source, days: number) => {
    const r = await act<{ count: number; bytes: number; root: string }>("plan-" + s.id, "disk", "archive", { id: s.id, days, confirm: false }, () => ({ count: 412, bytes: 3.1e9, root: `~/.${s.id}` }));
    if (!r) return;
    if (r.count === 0) setMsg(`No ${s.name.toLowerCase()} are older than ${days} days.`); else { setForGood(true); setPlan({ s, days, ...r }); }
  };
  const run = async () => {
    if (!plan) return; const p = plan; setPlan(null);
    const r = await act<{ count: number }>("archive", "disk", "archive", { id: p.s.id, days: p.days, permanent: forGood, confirm: true }, () => ({ count: p.count }));
    if (r) { setMsg(`Archived ${r.count} sessions. Unpack them from History.`); src.reload(); onChanged(); }
  };
  if (src.error) return <Empty title="Could not read agent data">{src.error}</Empty>;
  if (!src.data) return <Loading label="Measuring agent data…" />;
  return (
    <>
      {((d) => {
        const known = d.sources.reduce((a, s) => a + s.bytes, 0) + (d.docker.total ?? 0);
        const tierBytes = (t: Tier) => d.sources.filter((s) => s.tier === t).reduce((a, s) => a + s.bytes, 0) + (t === "rebuildable" ? d.docker.total ?? 0 : 0);
        return <>
          <Card pad>
            <div className="hero-top"><div><span className="fig big">{bytes(known)}</span> <span className="dim">across {d.sources.length + 1} places. {bytes(tierBytes("rebuildable"))} of it is rebuildable.</span></div></div>
            <Stack parts={TIERS.map((t) => ({ id: t.id, bytes: tierBytes(t.id), cls: `s ${TIER_CLS[t.id]}` }))} total={known} label="Agent data by what losing it would cost" />
          </Card>
          {msg && <Notice tone="ok">{msg}</Notice>}{error && <Notice tone="warn">{error}</Notice>}
          <Card>
            <Table rows={d.sources} rowKey={(s) => s.id} cols={[
              { id: "n", label: "Source", render: (s) => <div className="cell"><b>{s.name}</b><small className="dim">{s.detail}</small></div> },
              { id: "t", label: "Trust", render: (s) => <TierTag tier={s.tier} /> },
              { id: "k", label: "Keep for", render: (s) => s.archivable ? <ArchiveDays s={s} /> : <span className="dim">Rebuilt when needed</span> },
              { id: "b", label: "Size", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (s) => <b>{bytes(s.bytes)}</b> },
              { id: "a", label: "", align: "right", render: (s) => s.archivable
                ? <Btn disabled={!s.bytes || busy !== null} onClick={() => ask(s, daysFor(s))}>{busy === "plan-" + s.id ? "Looking…" : "Archive"}</Btn>
                : <Btn disabled={!s.bytes} onClick={() => onReview({ entries: d.clearable.filter((c) => c.source === s.id).map((c) => c.id), buildOnly: [], title: `Clear ${s.name}` })}>Clear</Btn> },
            ]} />
            <div className="docker-row"><div className="grow"><b>Docker and OrbStack</b><small className="dim">{d.docker.reclaimable != null ? `${bytes(d.docker.reclaimable)} reclaimable. The disk image shrinks after Docker compacts it.` : d.docker.state}</small></div><TierTag tier="rebuildable" /><b className="num">{d.docker.total != null ? bytes(d.docker.total) : "—"}</b><Btn disabled={d.docker.total == null} onClick={() => go("cleanup", "containers")}>Open</Btn></div>
          </Card>
          <p className="faint note">Not listed on purpose: your Documents, Photos, iCloud Drive, Mail and system files. If an agent or dev tool did not make it, it is not ours to remove.</p>
          <Confirm open={!!plan} title={`Archive ${plan?.count} sessions?`} confirm={`Archive ${plan ? bytes(plan.bytes) : ""}`} onCancel={() => setPlan(null)} onConfirm={run}
            body={plan && <>Sessions not touched for {plan.days} days, {bytes(plan.bytes)} in all, are packed into one compressed file in Afterward's folder, then the originals in {plan.root} are {forGood ? "deleted for good" : "moved to the Trash"}. They stop appearing in Traces until you unpack the archive from History.</>}
            aside={<HowToRemove permanent={forGood} onChange={setForGood} />} />
        </>;
      })(src.data)}
    </>
  );
}
const daysFor = (s: Source) => s.keep_days ?? 60;
function ArchiveDays({ s }: { s: Source }) {
  const [d, setD] = useState(daysFor(s));
  return <Pick label={`Archive ${s.name} after`} value={d} options={[14, 30, 60, 90, 180]} fmt={(v) => `Archive after ${v} days`} onChange={(v) => { setD(v); s.keep_days = v; }} />;
}

// ---- History --------------------------------------------------------------------------------------------------------------

function HistoryPane({ h, reload }: { h: History | null; reload: () => void }) {
  const { busy, error, act } = useAction();
  const [msg, setMsg] = useState<string | null>(null);
  if (!h) return <Loading label="Reading cleanup history…" />;
  const restore = async (id: string, name: string) => { const r = await act("r" + id, "disk", "restore", { id, confirm: true }, () => ({ ok: true })); if (r) { setMsg(`Restored ${name}.`); reload(); } };
  const unpack = async (name: string) => { const r = await act("u" + name, "disk", "archive_restore", { name, confirm: true }, () => ({ ok: true })); if (r) setMsg(`Unpacked ${name} back to where it came from.`); };
  const sm = h.summary;
  return <>
    {msg && <Notice tone="ok">{msg}</Notice>}{error && <Notice tone="warn">{error}</Notice>}
    <div className="two wide">
      <Card>
        <CardHead title="Recently removed" right={h.restores.length ? String(h.restores.length) : undefined} />
        <Table rows={h.restores} rowKey={(r) => r.id} empty="Nothing yet. When you remove a workspace, it appears here, with a way to bring it back when there is one."
          cols={[
            { id: "n", label: "Name", render: (r) => <div className="cell"><b className="trunc">{r.name}</b><small className="faint trunc">{ago(r.date)} · {r.trash ? "in the Trash" : r.repo && r.branch ? `recreate from ${r.branch}` : "cannot be restored"}</small></div> },
            { id: "b", label: "Size", align: "right", render: (r) => bytes(r.bytes) },
            { id: "a", label: "", align: "right", render: (r) => r.restored ? <Tag tone="green">Restored</Tag> : r.can_restore ? <Btn icon="undo" disabled={busy !== null} onClick={() => restore(r.id, r.name)}>{busy === "r" + r.id ? "Restoring…" : "Restore"}</Btn> : <Tag>Gone</Tag> },
          ]} />
      </Card>
      <Card>
        <CardHead title="Reclaimed, by day" right={`${sm.active_days} days · streak ${sm.current_streak}`} />
        <div className="cbody"><Contribution weeks={h.weeks} days={sm.days} />
          <dl className="kv"><dt>Total</dt><dd>{bytes(sm.total_bytes)} in {sm.runs} cleanups</dd><dt>Longest streak</dt><dd>{sm.longest_streak} days</dd>{sm.best && <><dt>Best day</dt><dd>{bytes(sm.best.bytes)} on {sm.best.day}</dd></>}</dl></div>
      </Card>
    </div>
    {h.archives.length > 0 && <Card><CardHead title="Archived transcripts" right="In Afterward's folder" />
      <Table rows={h.archives} rowKey={(a) => a.name} cols={[{ id: "n", label: "Archive", render: (a) => <b>{a.name}</b> }, { id: "b", label: "Size", align: "right", render: (a) => bytes(a.bytes) }, { id: "a", label: "", align: "right", render: (a) => <Btn disabled={busy !== null} onClick={() => unpack(a.name)}>{busy === "u" + a.name ? "Unpacking…" : "Unpack"}</Btn> }]} /></Card>}
    {h.recent.length > 0 && <Card><CardHead title="Recent cleanups" /><Table rows={h.recent} rowKey={(r) => r.date} cols={[{ id: "d", label: "When", render: (r) => ago(r.date) }, { id: "k", label: "What", render: (r) => <span>{r.kind}, {r.items} item{r.items === 1 ? "" : "s"}</span> }, { id: "b", label: "Freed", align: "right", render: (r) => <b>{bytes(r.bytes)}</b> }]} /></Card>}
  </>;
}
export { tierTitle };
