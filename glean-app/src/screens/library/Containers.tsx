import { useState } from "react";
import { Btn, Card, CardHead, Drawer, Empty, Page, StatStrip, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { bytes } from "../../format";
import { ActionUI, Check, plural, sampleOutcome, TierTag, useAction, useSet } from "./shared";
import type { DockerItem, DockerReport } from "./types";
import { Go as Link, href, useParam } from "../../links";

const KINDS: { id: DockerItem["kind"]; title: string; why: string }[] = [
  { id: "images", title: "Unused images", why: "No container uses these. Docker pulls them again when needed." },
  { id: "containers", title: "Stopped containers", why: "Not running. Their writable layers are lost." },
  { id: "volumes", title: "Unused volumes", why: "No container uses these. Databases and data stored there are deleted for good." },
  { id: "builder", title: "Build cache", why: "Layers from past builds. The next build is slower once." },
];

const it = (kind: DockerItem["kind"], name: string, detail: string, mb: number): DockerItem => ({
  key: `${kind}:${name}`, kind, name, detail, bytes: mb * 1e6, dangerous: kind === "volumes", tier: kind === "images" || kind === "builder" ? "rebuildable" : "onlyHere",
  command: kind === "images" ? `docker rmi ${name}` : kind === "containers" ? `docker rm ${name}` : kind === "volumes" ? `docker volume rm ${name}` : "docker builder prune -af",
});
const sample = (): DockerReport => ({
  installed: true, running: true, binary: "/usr/local/bin/docker", runtime: "OrbStack", error: null, reclaimable_bytes: 0,
  usage: [{ kind: "Images", total: "14", active: "3", size: "9.8GB", reclaimable: "6.1GB (62%)" }, { kind: "Containers", total: "6", active: "2", size: "210MB", reclaimable: "180MB (85%)" }, { kind: "Local Volumes", total: "5", active: "2", size: "3.2GB", reclaimable: "2.5GB (78%)" }, { kind: "Build Cache", total: "88", active: "0", size: "4.1GB", reclaimable: "4.1GB" }],
  items: [it("images", "nginx:latest", "3 weeks ago · 1.2GB not shared", 1200), it("images", "node:20", "5 months ago · 1.1GB not shared", 1100), it("containers", "old-db", "postgres:16 · Exited (0) 3 weeks ago", 12), it("volumes", "pgdata", "local", 2500), it("builder", "Build cache", "Everything Docker saved from past builds", 4100)],
  cache: [{ id: "vz3b", description: "[runtime 5/16] COPY --from=build /out/gateway /usr/local/bin/gateway", kind: "regular", bytes: 137e6, in_use: false, age: "46 hours ago" }, { id: "yv4l", description: "[build 2/9] RUN npm ci", kind: "regular", bytes: 480e6, in_use: false, age: "4 days ago" }],
});

export function Containers() {
  const state = useLoad(() => call<DockerReport>("library", "docker_scan", {}, sample), []);
  return <Page title="Containers" subtitle="Docker and OrbStack: images, stopped containers, volumes and build cache, one by one" state={state}
    actions={<Btn icon="refresh" onClick={state.reload} busy={state.loading}>{state.loading ? "Reading…" : "Refresh"}</Btn>}>{(d) => <Body d={d} reload={state.reload} />}</Page>;
}

function Body({ d, reload }: { d: DockerReport; reload: () => void }) {
  // Volumes are never ticked for you: data in them is deleted for good.
  const pick = useSet(d.items.filter((i) => !i.dangerous).map((i) => i.key));
  const [open, setOpen] = useState<Set<string>>(new Set(["images", "containers", "volumes", "builder"]));
  const act = useAction("docker_remove", () => sampleOutcome([{ name: "nginx:latest", path: "images:nginx:latest", kind: "images", bytes: 1.2e9, command: "docker rmi nginx:latest" }]), () => { pick.replace([]); reload(); });
  const chosen = d.items.filter((i) => pick.has(i.key));
  const [item, setItem] = useParam("item");
  const cur = d.items.find((i) => i.key === item) ?? null;
  const vols = chosen.filter((i) => i.kind === "volumes");

  if (!d.installed) return <Empty title="Docker is not installed">Install Docker Desktop or OrbStack, and this page lists what they hold. Nothing else on this Mac is affected.</Empty>;
  if (!d.running) return <Empty title="Docker is not running">{d.error ?? "Start Docker Desktop or OrbStack, then refresh."}</Empty>;
  const toggleOpen = (k: string) => setOpen((p) => { const n = new Set(p); if (n.has(k)) n.delete(k); else n.add(k); return n; });
  const cols = (kind: string): Col<DockerItem>[] => [
    { id: "pick", label: "", width: "32px", render: (i) => <Check on={pick.has(i.key)} onChange={() => pick.toggle(i.key)} label={`Select ${i.name}`} /> },
    { id: "name", label: "Name", render: (i) => <span className="lib-name"><b><Link to={href("cleanup", "containers", { item: i.key })}>{i.name}</Link></b><small className="dim">{i.detail}</small></span> },
    { id: "cmd", label: "Command", render: (i) => <code className="mono dim">{i.command}</code> },
    { id: "tier", label: "If you regret it", render: (i) => <TierTag tier={i.tier} label={kind === "volumes" ? "Data is lost" : kind === "containers" ? "Layer is lost" : "Comes back"} /> },
    { id: "size", label: "Size", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (i) => i.bytes ? bytes(i.bytes) : "" },
  ];
  return <>
    <StatStrip stats={[
      { label: "Runtime", value: d.runtime ?? "Docker", note: d.binary ?? undefined },
      ...d.usage.slice(0, 3).map((u) => ({ label: u.kind, value: u.size, note: `${u.total} total, ${u.active} active · reclaimable ${u.reclaimable}` })),
    ]} />
    {KINDS.map((k) => {
      const list = d.items.filter((i) => i.kind === k.id);
      const all = list.length > 0 && list.every((i) => pick.has(i.key));
      return <Card key={k.id}>
        <div className="lib-sec">
          <button className="lib-sec-h" aria-expanded={open.has(k.id)} onClick={() => toggleOpen(k.id)}>
            <span aria-hidden="true">{open.has(k.id) ? "▾" : "▸"}</span>
            <span><b>{k.title}</b><small className={k.id === "volumes" ? "lib-warn" : "dim"}>{k.why}</small></span>
            <span className="dim num">{list.length ? `${plural(list.length, "item")} · ${bytes(list.reduce((a, i) => a + i.bytes, 0))}` : "Nothing to remove"}</span>
          </button>
          {list.length > 1 && <Btn onClick={() => list.forEach((i) => { if (pick.has(i.key) === all) pick.toggle(i.key); })}>{all ? "Clear" : "Select all"}</Btn>}
        </div>
        {open.has(k.id) && (list.length ? <Table cols={cols(k.id)} rows={[...list].sort((a, b) => b.bytes - a.bytes)} rowKey={(i) => i.key} onRow={(i) => pick.toggle(i.key)} /> : <p className="empty">Nothing to remove.</p>)}
        {open.has(k.id) && k.id === "builder" && d.cache.length > 0 && <div className="lib-cache"><CardHead title="Cache records" right="Docker clears these together, not one at a time" />
          <ul className="lib-list pad-x">{d.cache.slice(0, 25).map((c) => <li key={c.id}><span className="grow"><b className="mono">{c.description || c.id}</b><small className="dim">{c.kind} · {c.age}</small></span>{c.in_use && <Tag tone="amber">In use</Tag>}<span className="num">{bytes(c.bytes)}</span></li>)}</ul>
          {d.cache.length > 25 && <p className="empty">and {d.cache.length - 25} more</p>}</div>}
      </Card>;
    })}
    <div className="lib-sel"><span className="dim">{chosen.length ? `${plural(chosen.length, "item")} selected · ${bytes(chosen.reduce((a, i) => a + i.bytes, 0))}` : "Choose what to remove."}{" "}OrbStack returns freed space to macOS automatically. Docker Desktop may keep it until you restart it.</span>
      <Btn icon="play" primary disabled={!chosen.length || act.busy} onClick={() => act.review({ keys: chosen.map((i) => i.key) })}>Review {plural(chosen.length, "command")}</Btn></div>
    <Drawer open={!!cur} onClose={() => setItem(null)} title={cur?.name}>{cur && <>
      <p className="lib-note">{KINDS.find((k) => k.id === cur.kind)?.why}</p>
      <dl className="kv"><dt>Kind</dt><dd>{KINDS.find((k) => k.id === cur.kind)?.title}</dd><dt>Details</dt><dd>{cur.detail}</dd><dt>Size</dt><dd>{cur.bytes ? bytes(cur.bytes) : "Not reported"}</dd><dt>Command</dt><dd className="mono">{cur.command}</dd></dl>
      <Btn onClick={() => pick.toggle(cur.key)}>{pick.has(cur.key) ? "Take out of the selection" : "Add to the selection"}</Btn></>}</Drawer>
    <ActionUI a={act} trash={false} title={(o) => `Run ${plural(o.items.length, "docker command")}?`} confirm={(o) => `Remove ${bytes(o.bytes)}`}
      extra={vols.length ? <p className="lib-note"><b>Includes {plural(vols.length, "volume")}: {vols.slice(0, 3).map((v) => v.name).join(", ")}.</b> Data stored in a volume is deleted for good and cannot be restored.</p> : null} />
  </>;
}
