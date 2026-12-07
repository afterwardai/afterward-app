import { Loading } from "../../brand";
import { useMemo, useState } from "react";
import { Btn, Card, CardHead, Drawer, Empty, PageHead, SampleBanner, Seg, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { bytes } from "../../format";
import { ActionUI, Bar0, Check, Chips, plural, sampleOutcome, SearchBox, since, tilde, TierTag, useAction, useSet } from "./shared";
import { Treemap } from "./Treemap";
import type { BigFile, DupGroup, DupScan, FolderScan, LargeScan } from "./types";
import { Go as Link, href, navigate, useParam } from "../../links";

type Mode = "large" | "dups" | "folders";

export function Files() {
  const [picked, setPicked] = useState<Mode>("large");
  const [folder, setFolder] = useParam("folder"); // a folder in the address opens the folder map there
  const mode: Mode = folder ? "folders" : picked;
  const setMode = (m: Mode) => { setFolder(null); setPicked(m); };
  return <div className="page">
    <PageHead title="Files" subtitle="Large and old files, duplicates and the folder map" actions={<Seg value={mode} onChange={setMode} options={[{ id: "large", label: "Large and old" }, { id: "dups", label: "Duplicates" }, { id: "folders", label: "Folders" }]} />} />
    {mode === "large" ? <Large /> : mode === "dups" ? <Dups /> : <Folders />}
  </div>;
}

// ---- Large and old ----------------------------------------------------------------------------------------------

const f = (path: string, mb: number, kind: BigFile["kind"], days: number, tier: BigFile["tier"] = "onlyHere"): BigFile => {
  const name = path.split("/").pop()!;
  return { path: "/Users/me/" + path, name, folder: "~/" + path.split("/").slice(0, -1).join("/"), bytes: mb * 1e6, opened: new Date(Date.now() - days * 864e5).toISOString(), days_unused: days, in_cloud: false, kind, tier, regret: tier === "rebuildable" ? "Download again" : "Only here", package: false };
};
const sampleLarge = (): LargeScan => {
  const files = [f("Movies/Recordings/Product launch recording.mov", 4200, "Movies", 430), f("Downloads/project-backup-2024.zip", 2900, "Archives", 480), f("Downloads/Xcode_16.2.dmg", 2400, "Disk images", 270, "rebuildable"), f("Pictures/wedding-photos-export.zip", 1000, "Archives", 700), f("VMs/Ubuntu.utm", 640, "Virtual machines", 30)];
  return { files, count: files.length, total_bytes: files.reduce((a, x) => a + x.bytes, 0), min_bytes: 1e8, root: "/Users/me" };
};

type SizeFilter = "100" | "500" | "year" | "downloads" | "movies" | "images" | "archives";
const SIZE: { id: SizeFilter; label: string; ok: (x: BigFile) => boolean }[] = [
  { id: "100", label: "Over 100 MB", ok: () => true },
  { id: "500", label: "Over 500 MB", ok: (x) => x.bytes >= 5e8 },
  { id: "year", label: "Not opened in a year", ok: (x) => (x.days_unused ?? 0) >= 365 },
  { id: "downloads", label: "Downloads", ok: (x) => /\/Downloads\//.test(x.path) },
  { id: "movies", label: "Movies", ok: (x) => x.kind === "Movies" },
  { id: "images", label: "Disk images", ok: (x) => x.kind === "Disk images" },
  { id: "archives", label: "Archives", ok: (x) => x.kind === "Archives" },
];
const KINDS: BigFile["kind"][] = ["Movies", "Virtual machines", "Archives", "Disk images", "Other"];

function Large() {
  const state = useLoad(() => call<LargeScan>("library", "files_large", { min_bytes: 100_000_000 }, sampleLarge), []);
  const [flt, setFlt] = useState<SizeFilter>("500");
  const [q, setQ] = useState("");
  const [open, setOpen] = useParam("file");
  const checked = useSet();
  const act = useAction("files_remove", () => sampleOutcome([{ name: "Xcode_16.2.dmg", path: "/Users/me/Downloads/Xcode_16.2.dmg", kind: "File", bytes: 2.4e9 }]), () => { checked.replace([]); setOpen(null); state.reload(); });
  const all = state.data?.files ?? [];
  const rows = useMemo(() => all.filter((x) => SIZE.find((s) => s.id === flt)!.ok(x) && (!q || x.name.toLowerCase().includes(q.toLowerCase()))), [all, flt, q]);
  const cur = all.find((x) => x.path === open) ?? null;
  const picked = all.filter((x) => checked.has(x.path));
  const byKind = KINDS.map((k) => ({ k, b: all.filter((x) => x.kind === k).reduce((a, x) => a + x.bytes, 0) }));
  const top = Math.max(1, ...byKind.map((x) => x.b));

  if (state.error) return <Empty title="Could not read this Mac">{state.error}</Empty>;
  if (state.loading && !state.data) return <Loading label="Looking for big files in your home folder. This can take a minute on a large disk." />;
  const cols: Col<BigFile>[] = [
    { id: "pick", label: "", width: "32px", render: (x) => <Check on={checked.has(x.path)} onChange={() => checked.toggle(x.path)} label={`Select ${x.name}`} /> },
    { id: "name", label: "File", sort: (a, b) => a.name.localeCompare(b.name), render: (x) => <span className="lib-name"><b><Link to={href("cleanup", "files", { file: x.path })}>{x.name}</Link></b><small className="mono">{x.folder}</small></span> },
    { id: "kind", label: "Kind", render: (x) => <span className="dim">{x.kind}</span> },
    { id: "regret", label: "If you regret it", render: (x) => <TierTag tier={x.tier} label={x.regret} /> },
    { id: "size", label: "Size", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (x) => <span className="num">{bytes(x.bytes)}</span> },
    { id: "opened", label: "Last opened", align: "right", sort: (a, b) => (a.days_unused ?? 0) - (b.days_unused ?? 0), render: (x) => <span className="dim num">{since(x.opened, "Unknown")}</span> },
  ];
  return <>
    {state.sample && <SampleBanner />}
    <Card pad><div className="lib-kinds">{byKind.map(({ k, b }) => <div key={k}><span><span className="dim">{k}</span><b>{b ? bytes(b) : "None"}</b></span><Bar0 value={b / top} /></div>)}</div></Card>
    <div className="lib-bar"><Chips label="Filter files" value={flt} onChange={setFlt} options={SIZE.map((s) => ({ id: s.id, label: s.label }))} /><SearchBox value={q} onChange={setQ} label="Search files" /></div>
    <Card>{all.length === 0 ? <p className="empty">No big files found. Files over 100 MB in your home folder show up here.</p> : rows.length === 0
      ? <div className="empty">Nothing matches this filter. <Btn onClick={() => { setFlt("100"); setQ(""); }}>Show everything over 100 MB</Btn></div>
      : <Table cols={cols} rows={rows} rowKey={(x) => x.path} onRow={(x) => setOpen(x.path)} selected={open} />}</Card>
    <div className="lib-sel"><span className="dim">{picked.length ? `${plural(picked.length, "file")} selected · ${bytes(picked.reduce((a, x) => a + x.bytes, 0))}` : `${plural(rows.length, "file")} · ${bytes(rows.reduce((a, x) => a + x.bytes, 0))}`}</span>
      <Btn primary icon="trash" disabled={!picked.length || act.busy} onClick={() => act.review({ paths: picked.map((x) => x.path) })}>Review {picked.length} for the Trash</Btn></div>
    <Drawer open={!!open && !cur && !!state.data} onClose={() => setOpen(null)} title="Not found"><p className="dim">This file is not among the large files on this Mac now.</p></Drawer>
    <Drawer open={!!cur} onClose={() => setOpen(null)} title={cur?.name}>{cur && <>
      <div className="lib-tags"><TierTag tier={cur.tier} label={cur.regret} />{(cur.days_unused ?? 0) >= 365 && <Tag>Not opened in a year</Tag>}</div>
      <dl className="kv"><dt>Kind</dt><dd>{cur.kind}</dd><dt>Size</dt><dd>{bytes(cur.bytes)}</dd><dt>Where</dt><dd className="mono">{cur.folder}</dd><dt>Last opened</dt><dd>{since(cur.opened, "Unknown")}</dd></dl>
      <p className="lib-note">{cur.tier === "rebuildable" ? "Safe to remove. Download it again from the vendor." : "Check before you remove. Nothing else has a copy. In the Trash you can put it back."}</p>
      <Btn icon="trash" primary disabled={act.busy} onClick={() => act.review({ paths: [cur.path] })}>Review move to Trash · {bytes(cur.bytes)}</Btn></>}</Drawer>
    <ActionUI a={act} title={(o) => `Move ${o.items.length === 1 ? o.items[0].name : plural(o.items.length, "item")} to the Trash?`} confirm={(o) => `Move ${bytes(o.bytes)} to the Trash`} />
  </>;
}

// ---- Duplicates -------------------------------------------------------------------------------------------------

const dg = (size: number, names: string[], keep = 0): DupGroup => ({ size, hash: names.join(), keep, reclaim: size * (names.length - 1), files: names.map((n) => ({ path: "/Users/me/" + n, name: n.split("/").pop()!, folder: "~/" + n.split("/").slice(0, -1).join("/"), modified: new Date(Date.now() - 40 * 864e5).toISOString() })) });
const sampleDups = (): DupScan => { const groups = [dg(31e6, ["Documents/AI Engineering.pdf", "Downloads/AI Engineering.pdf", "Downloads/AI Engineering (1).pdf"]), dg(24e6, ["Documents/Inference Engineering.pdf", "Downloads/Inference Engineering.pdf"])]; return { groups, group_count: 2, scanned_files: 5766, reclaim: groups.reduce((a, g) => a + g.reclaim, 0), duplicate_files: 3, roots: ["/Users/me/Downloads", "/Users/me/Documents"] }; };

function Dups() {
  const [min, setMin] = useState("1000000");
  const [go, setGo] = useState(0);
  const state = useLoad(() => go === 0 ? Promise.resolve({ data: null as DupScan | null, sample: false }) : call<DupScan | null>("library", "dups_scan", { min_bytes: +min }, sampleDups), [go]);
  const [keep, setKeep] = useState<Record<string, string>>({});
  const act = useAction("dups_remove", () => sampleOutcome([{ name: "AI Engineering (1).pdf", path: "/Users/me/Downloads/AI Engineering (1).pdf", kind: "Duplicate", bytes: 31e6 }]), () => setGo((n) => n + 1));
  const d = state.data;
  const keeper = (g: DupGroup) => keep[g.hash] ?? g.files[g.keep].path;
  const plan = (d?.groups ?? []).map((g) => ({ keep: keeper(g), remove: g.files.map((x) => x.path).filter((p) => p !== keeper(g)) }));
  const total = (d?.groups ?? []).reduce((a, g) => a + g.size * (g.files.length - 1), 0);
  return <>
    {state.sample && <SampleBanner />}
    <Card pad><div className="lib-bar">
      <span><b>Find duplicates</b><small className="dim">Compares size first, then the contents of every candidate. Looks in Downloads, Documents, Desktop, Pictures, Movies and Music.</small></span>
      <span className="acts"><label className="dim">Ignore files under <select className="search" value={min} onChange={(e) => setMin(e.target.value)}><option value="100000">100 KB</option><option value="1000000">1 MB</option><option value="10000000">10 MB</option><option value="100000000">100 MB</option></select></label>
        <Btn icon="scan" primary onClick={() => setGo((n) => n + 1)} disabled={state.loading}>{state.loading ? "Comparing…" : d ? "Analyze again" : "Analyze"}</Btn></span></div></Card>
    {state.error && <Empty title="Could not scan">{state.error}</Empty>}
    {d && d.groups.length === 0 && <Empty title="No meaningful duplicates found">{`${d.scanned_files.toLocaleString()} files compared. Try a smaller size limit to look for more.`}</Empty>}
    {d && d.groups.length > 0 && <>
      <StatStrip stats={[{ label: "Could be freed", value: bytes(d.reclaim), note: `${plural(d.duplicate_files, "extra copy", "extra copies")} in ${plural(d.group_count, "group")}` }, { label: "Files compared", value: d.scanned_files.toLocaleString(), note: "same size and same contents, byte for byte" }, { label: "You keep", value: plural(d.groups.length, "file"), note: "one copy of each always stays" }]} />
      {d.groups.map((g) => <Card key={g.hash}>
        <CardHead title={`${g.files.length} copies · ${bytes(g.size)} each`} right={`${bytes(g.size * (g.files.length - 1))} to free`} />
        <ul className="lib-list pad-x" role="radiogroup" aria-label="Copy to keep">{g.files.map((x) => <li key={x.path}>
          <input type="radio" className="lib-check" name={g.hash} checked={keeper(g) === x.path} onChange={() => setKeep({ ...keep, [g.hash]: x.path })} aria-label={`Keep ${x.path}`} />
          <span className="grow"><b>{x.name}</b><small className="mono dim">{x.folder}</small></span>
          {keeper(g) === x.path ? <Tag tone="green">Keep</Tag> : <Tag>Move to Trash</Tag>}<span className="dim num">{since(x.modified, "")}</span></li>)}</ul>
      </Card>)}
      <div className="lib-sel"><span className="dim">Afterward never removes the last copy: the copy marked Keep stays, and each file is compared again before it moves.</span>
        <Btn icon="trash" primary disabled={act.busy} onClick={() => act.review({ groups: plan })}>Review {plural(d.duplicate_files, "duplicate")} · {bytes(total)}</Btn></div>
    </>}
    <ActionUI a={act} title={(o) => `Move ${plural(o.items.length, "duplicate")} to the Trash?`} confirm={(o) => `Move ${bytes(o.bytes)} to the Trash`} />
  </>;
}

// ---- Folders ----------------------------------------------------------------------------------------------------

const fe = (name: string, gb: number, dir = true) => ({ name, path: "/Users/me/" + name, bytes: gb * 1e9, is_dir: dir, modified: null, share: 0 });
const sampleFolders = (): FolderScan => { const e = [fe("Library", 84), fe("Developer", 52), fe("Movies", 31), fe("Documents", 12), fe("Downloads", 9), fe("Pictures", 6), fe(".cache", 4)]; const t = e.reduce((a, x) => a + x.bytes, 0); return { path: "/Users/me", parent: "/Users", shown: "~", total_bytes: t, entries: e.map((x) => ({ ...x, share: x.bytes / t })) }; };

function Folders() {
  const [path, setPath] = useParam("folder");
  const state = useLoad(() => call<FolderScan>("library", "folders", path ? { path } : {}, sampleFolders), [path]);
  const d = state.data;
  const into = (p: string) => href("cleanup", "files", { folder: p });
  const down = (p: string) => navigate(into(p)); // a new history entry, so Back goes up again
  const up = () => setPath(d?.parent ?? null);
  const cols: Col<FolderScan["entries"][number]>[] = [
    { id: "name", label: "Name", sort: (a, b) => a.name.localeCompare(b.name), render: (e) => e.is_dir ? <Link to={into(e.path)}>{e.name}/</Link> : <span>{e.name}</span> },
    { id: "share", label: "Share", render: (e) => <Bar0 value={e.share} /> },
    { id: "size", label: "Size", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (e) => <span className="num">{bytes(e.bytes)}</span> },
    { id: "mod", label: "Changed", align: "right", render: (e) => <span className="dim">{since(e.modified, "")}</span> },
  ];
  return <>
    {state.sample && <SampleBanner />}
    <div className="lib-bar"><span className="lib-inline"><b className="mono">{d ? tilde(d.path) : "~"}</b>{d && <span className="dim"> · {bytes(d.total_bytes)}</span>}</span>
      <span className="acts"><Btn icon="up" disabled={!d?.parent || d.shown === "~"} onClick={up}>Up one folder</Btn><Btn icon="scan" onClick={state.reload} busy={state.loading}>{state.loading ? "Measuring…" : "Measure again"}</Btn></span></div>
    {state.error && <Empty title="Could not read this folder">{state.error}</Empty>}
    {state.loading && !d && <Loading label="Measuring your folders. The Library folder can take a minute." />}
    {d && <>
      <Card pad><Treemap label="Folder sizes" fmt={bytes} tiles={d.entries.map((e) => ({ id: e.path, label: e.name, bytes: e.bytes }))} onPick={(p) => { const e = d.entries.find((x) => x.path === p); if (e?.is_dir) down(p); }} /></Card>
      <Card><Table cols={cols} rows={d.entries} rowKey={(e) => e.path} onRow={(e) => e.is_dir && down(e.path)} empty="This folder is empty." /></Card>
      <p className="dim">Sizes are space on disk. To remove something, find it in Large and old, or in Apps and Models.</p></>}
  </>;
}
