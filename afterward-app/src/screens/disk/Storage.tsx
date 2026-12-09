import { Loading } from "../../brand";
import { useState } from "react";
import { call } from "../../api";
import { bytes, percent } from "../../format";
import { Btn, Card, CardHead, Empty, Page, Seg, Table, Tag, useLoad } from "../../kit";
import { FreeChart, Stack, Treemap } from "./charts";
import { sampleCategories, sampleMap, sampleStorage } from "./samples";
import type { Category, MapResult, StorageNow } from "./types";
import { Go as Link, href } from "../../links";

type Go = (area: string, page?: string) => void;
const CLS: Record<string, string> = { developer: "k0", apps: "k1", agent: "k2", media: "k3", documents: "k4", system: "k5" };
const goto = (go: Go, to: string | null) => { if (to) { const [a, p] = to.split("/"); go(a, p); } };

export function StorageMap({ go }: { go: Go }) {
  const [hours, setHours] = useState<24 | 168>(24);
  const now = useLoad(() => call<StorageNow>("disk", "storage", { hours }, sampleStorage), [hours], 30_000);
  const [force, setForce] = useState(false);
  const cats = useLoad(() => call<Category[]>("disk", "categories", { force }, sampleCategories), [force]);
  const map = useLoad(() => call<MapResult>("disk", "map", { force }, sampleMap), [force]);
  const measuring = cats.loading || map.loading;
  return (
    <Page title="Storage map" subtitle="Your disk, and what you can clear" state={now}
      actions={<Btn onClick={() => { if (force) { cats.reload(); map.reload(); } else setForce(true); }} icon="scan" busy={measuring}>{measuring ? "Measuring…" : "Measure again"}</Btn>}>
      {(d) => <>
        {d.alerts.map((a) => <Card key={a.kind} pad className="alert-card"><div className="row-flex"><Tag tone="amber">{a.kind === "low" ? "Low space" : "Filling fast"}</Tag><b>{a.title}</b></div><p className="dim">{a.message}</p><div className="acts"><Btn primary onClick={() => go("cleanup", "clean")}>Review what to clear</Btn><Btn onClick={() => go("agents", "tools")}>See agents</Btn></div></Card>)}
        <Hero d={d} cats={cats.data} />
        <div className="two wide">
          <Categories d={d} cats={cats.data} go={go} loading={cats.loading} error={cats.error} />
          <Wins d={d} map={map.data} go={go} />
        </div>
        <Card>
          <CardHead title="Free space over time" right={<Seg value={String(hours) as "24" | "168"} onChange={(v) => setHours(Number(v) as 24 | 168)} options={[{ id: "24", label: "24 hours" }, { id: "168", label: "7 days" }]} />} />
          <div className="cbody"><FreeChart samples={d.samples} floor={d.floor_bytes} /></div>
        </Card>
        <Card>
          <CardHead title="Your home folder, to scale" right={map.data ? bytes(map.data.home_total) : undefined} />
          <div className="cbody">
            {map.loading && !map.data ? <Loading compact label="Measuring your home folder. This takes a minute the first time." />
              : map.error ? <p className="dim">Could not measure: {map.error}</p>
              : map.data && map.data.tree.bytes > 0 ? <Treemap root={map.data.tree} onOpen={() => go("cleanup", "clean")} />
              : <p className="dim">Nothing to show yet.</p>}
          </div>
        </Card>
        {map.data && <Hotspots map={map.data} go={go} />}
      </>}
    </Page>
  );
}

function Hero({ d, cats }: { d: StorageNow; cats: Category[] | null }) {
  const disk = d.disk;
  const [num, unit] = bytes(disk.free).split(" ");
  const known = cats ?? [];
  const rest = Math.max(0, disk.used - known.reduce((a, c) => a + c.bytes, 0));
  const parts = [...known.map((c) => ({ id: c.id, bytes: c.bytes, cls: `s ${CLS[c.id] ?? "k5"}` })), ...(cats ? [{ id: "system", bytes: rest, cls: "s k5" }] : [{ id: "used", bytes: disk.used, cls: "s k5" }])];
  return (
    <Card pad className="hero">
      <div className="hero-top">
        <div><span className="fig big">{num}</span> <span className="unit dim">{unit} free</span></div>
        <div className="right"><b>{disk.name}</b><br /><span className="dim">{bytes(disk.used)} used of {bytes(disk.total)}</span></div>
      </div>
      <Stack parts={parts} total={disk.total} label={`${percent(disk.used, disk.total)}% of the disk is used`} />
      <ul className="legend">
        {cats ? [...known, { id: "system", name: "System and other", bytes: rest }].map((c) => <li key={c.id}><i className={`sw-cat ${CLS[c.id] ?? "k5"}`} />{c.name} <span className="faint">{bytes(c.bytes)}</span></li>)
          : <li className="faint">Measuring what takes the room…</li>}
      </ul>
    </Card>
  );
}

function Categories({ d, cats, go, loading, error }: { d: StorageNow; cats: Category[] | null; go: Go; loading: boolean; error: string | null }) {
  if (error) return <Empty title="What takes the room">{error}</Empty>;
  const rows = [...(cats ?? []), ...(cats ? [{ id: "system", name: "System and other", bytes: Math.max(0, d.disk.used - cats.reduce((a, c) => a + c.bytes, 0)), folders: [], goto: null } as Category] : [])].sort((a, b) => b.bytes - a.bytes);
  const top = Math.max(1, ...rows.map((r) => r.bytes));
  return (
    <Card>
      <CardHead title="What takes the room" right={loading ? "Measuring…" : undefined} />
      {!rows.length ? <Loading compact label="Measuring…" /> : <ul className="catlist">{rows.map((c) => (
        <li key={c.id}>
          <button className="cat" disabled={!c.goto} onClick={() => goto(go, c.goto)} aria-label={`${c.name}, ${bytes(c.bytes)}${c.goto ? ". Open" : ""}`}>
            <span className="cat-top"><i className={`sw-cat ${CLS[c.id] ?? "k5"}`} /><b>{c.name}</b><span className="grow" /><span className="num">{bytes(c.bytes)}</span>{c.goto && <span className="faint" aria-hidden>›</span>}</span>
            <span className="meter"><i className={CLS[c.id] ?? "k5"} style={{ width: `${(c.bytes / top) * 100}%` }} /></span>
          </button>
        </li>))}</ul>}
      <p className="faint note">Measured from your home folder and the apps folder. System and other is everything else the system reports as used.</p>
    </Card>
  );
}

function Wins({ d, map, go }: { d: StorageNow; map: MapResult | null; go: Go }) {
  const clearable = map?.hotspots.filter((h) => h.cleanable) ?? [];
  const win = (title: string, sub: string, value: number | null, action: string | null, to: () => void) => (
    <li className="win"><div className="grow"><b>{title}</b><small>{sub}</small></div><span className="num">{value ? bytes(value) : "–"}</span>{action && <Btn onClick={to}>{action}</Btn>}</li>
  );
  return (
    <Card>
      <CardHead title="Quickest ways to get space back" />
      <ul className="winlist">
        {win("Developer and cache clutter", d.safe_bytes > 0 ? "Safe to clear, nothing lost" : "Scan to find build folders, caches and merged workspaces", d.safe_bytes, d.safe_bytes > 0 ? "Review" : "Scan", () => go("cleanup", "clean"))}
        {win("Big rebuildable folders", `${clearable.length} found in your home folder`, clearable.reduce((a, h) => a + h.bytes, 0), clearable.length ? "See below" : null, () => document.getElementById("hotspots")?.scrollIntoView({ behavior: "smooth" }))}
        {win("Apps you have not opened in 90 days", "On the Apps page", null, "Review", () => go("cleanup", "apps"))}
        {win("Big files over 500 MB", "On the Files page", null, "Review", () => go("cleanup", "files"))}
      </ul>
    </Card>
  );
}

function Hotspots({ map, go }: { map: MapResult; go: Go }) {
  return (
    <Card>
      <div id="hotspots" />
      <CardHead title="Biggest folders" right="Over 1 GB" />
      <Table rows={map.hotspots} rowKey={(h) => h.path}
        empty="No single folder over 1 GB stands out."
        cols={[
          { id: "size", label: "Size", align: "right", width: "90px", sort: (a, b) => a.bytes - b.bytes, render: (h) => <b>{bytes(h.bytes)}</b> },
          { id: "folder", label: "Folder", render: (h) => <div className="cell"><b className="trunc"><Link to={href("cleanup", "files", { folder: h.path })} title="Look inside">{h.name}</Link></b><small className="mono faint trunc">{h.parent}</small></div> },
          { id: "what", label: "What it is", render: (h) => <span className="dim">{h.hint ?? "Open it in Files to look inside."}</span> },
          { id: "safe", label: "", width: "120px", render: (h) => h.cleanable ? <Btn onClick={() => go("cleanup", "clean")}>Review</Btn> : <span className="faint">Not auto-clearable</span> },
        ]} />
    </Card>
  );
}
