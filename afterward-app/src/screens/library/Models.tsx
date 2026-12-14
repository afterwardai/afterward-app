import { useMemo, useState } from "react";
import { Btn, Card, Drawer, HowToRemove, Page, Table, Tag, useLoad, type Col } from "../../kit";
import { call } from "../../api";
import { bytes } from "../../format";
import { ActionUI, Check, Meter, plural, sampleOutcome, SearchBox, since, tilde, useAction, useSet } from "./shared";
import type { Drive, Model, ModelsScan, MovePlan } from "./types";
import { Go as Link, href, useParam } from "../../links";

type View = "all" | "dups" | "move" | string;
const SHADE = [0.85, 0.65, 0.5, 0.38, 0.28, 0.2, 0.14, 0.1];
const FOLDERS_KEY = "afterward.library.modelFolders";
const loadFolders = (): string[] => { try { return JSON.parse(localStorage.getItem(FOLDERS_KEY) ?? "[]"); } catch { return []; } };

const mk = (name: string, source: string, label: string, gb: number, days: number, extra: Partial<Model> = {}): Model => ({
  id: `/Users/me/${source}/${name}`, path: `/Users/me/${source}/${name}`, shown_path: `~/${source}/${name}`, name, source, source_label: label, bytes: gb * 1e9, local_bytes: gb * 1e9, format: "GGUF",
  modified: new Date(Date.now() - days * 864e5).toISOString(), last_used: new Date(Date.now() - days * 864e5).toISOString(), days_unused: days, ollama_tag: null, linked_to: null, is_dir: false,
  big: gb >= 10, can_move: true, tier: source === "ollama" || source === "huggingface" ? "rebuildable" : "onlyHere", duplicate: false, dup_group: null, duplicate_of: [], advice: null, ...extra,
});
const sample = (): ModelsScan => {
  const items = [
    mk("llama3.3:70b", "ollama", "Ollama", 42.5, 4, { ollama_tag: "llama3.3:70b", can_move: false }),
    mk("black-forest-labs/FLUX.1-dev", "huggingface", "Hugging Face", 23.8, 60, { format: "Hub snapshot", is_dir: true, advice: "Not used in 60 days. Move it to an external drive and a link stays here." }),
    mk("qwen2.5-coder:32b", "ollama", "Ollama", 19.9, 75, { ollama_tag: "qwen2.5-coder:32b", can_move: false }),
    mk("Mistral-Small-3.1-24B-Instruct-Q4_K_M.gguf", "lmstudio", "LM Studio", 14.3, 170, { advice: "Not used in 170 days. Move it to an external drive and a link stays here." }),
    mk("mlx-community/Qwen3-1.7B-bf16", "huggingface", "Hugging Face", 4.5, 24, { format: "MLX", is_dir: true }),
    mk("sd_xl_base_1.0.safetensors", "comfyui", "ComfyUI", 6.9, 100, { format: "safetensors", duplicate: true, dup_group: 0, duplicate_of: ["/Users/me/comfyui/unet/sd_xl_base_1.0.safetensors"] }),
    mk("gemma3-12b.gguf", "folders", "Your folders", 8.2, 200, { linked_to: "/Volumes/Archive SSD/gemma3-12b.gguf", local_bytes: 0, can_move: false }),
  ];
  return {
    items, total_bytes: items.reduce((a, m) => a + m.local_bytes, 0), duplicate_reclaim: 6.9e9, ollama: { installed: true, binary: "/opt/homebrew/bin/ollama" }, missing_folders: [],
    sources: ["ollama:Ollama", "lmstudio:LM Studio", "huggingface:Hugging Face", "llamacpp:llama.cpp", "comfyui:ComfyUI", "whisper:Whisper", "apps:Jan and GPT4All", "folders:Your folders"].map((s) => { const [id, label] = s.split(":"); const m = items.filter((x) => x.source === id); return { id, label, count: m.length, bytes: m.reduce((a, x) => a + x.local_bytes, 0) }; }),
    drives: [{ name: "Archive SSD", path: "/Volumes/Archive SSD", free: 820e9, total: 2e12, removable: true }],
  };
};

export function Models() {
  const [folders, setFolders] = useState<string[]>(loadFolders);
  const state = useLoad(() => call<ModelsScan>("library", "models_scan", { extra: folders }, sample), [folders.join("|")]);
  return <Page title="Models" subtitle="Local AI models and caches: what each costs, what is duplicated, what to move off this disk" state={state}
    actions={<><Btn icon="export" onClick={() => state.data && exportMd(state.data)} disabled={!state.data}>Export list</Btn><Btn icon="scan" onClick={state.reload} busy={state.loading}>{state.loading ? "Scanning…" : "Scan again"}</Btn></>}>
    {(d) => <Body d={d} reload={state.reload} folders={folders} setFolders={(f) => { localStorage.setItem(FOLDERS_KEY, JSON.stringify(f)); setFolders(f); }} />}</Page>;
}

function exportMd(d: ModelsScan) {
  let s = `# Local AI models\n\n${d.items.length} items · ${bytes(d.total_bytes)}\n\n| Name | Source | Size | Last used | Path | Notes |\n|---|---|---|---|---|---|\n`;
  for (const m of d.items) s += `| ${m.name} | ${m.source_label} | ${bytes(m.bytes)} | ${m.last_used?.slice(0, 10) ?? ""} | ${m.shown_path} | ${[m.duplicate && "duplicate", m.big && "10 GB+", m.linked_to && "on drive"].filter(Boolean).join(", ")} |\n`;
  const a = document.createElement("a"); a.href = URL.createObjectURL(new Blob([s], { type: "text/markdown" })); a.download = "ai-models.md"; a.click(); URL.revokeObjectURL(a.href);
}

function Body({ d, reload, folders, setFolders }: { d: ModelsScan; reload: () => void; folders: string[]; setFolders: (f: string[]) => void }) {
  const [view, setView] = useState<View>("all");
  const [q, setQ] = useState("");
  const [open, setOpen] = useParam("model");
  const [newFolder, setNewFolder] = useState("");
  const checked = useSet();
  const act = useAction("models_remove", () => sampleOutcome([{ name: "qwen2.5-coder:32b", path: "/Users/me/ollama/qwen2.5-coder:32b", kind: "Ollama model", bytes: 19.9e9, command: "ollama rm qwen2.5-coder:32b" }]), () => { checked.replace([]); setOpen(null); reload(); });
  const rows = useMemo(() => d.items.filter((m) => (view === "all" || (view === "dups" ? m.duplicate : view === "move" ? !!m.advice : m.source === view)) && (!q || (m.name + m.path).toLowerCase().includes(q.toLowerCase()))), [d.items, view, q]);
  const cur = d.items.find((m) => m.id === open || m.name === open) ?? null;
  const picked = d.items.filter((m) => checked.has(m.id));
  const suggested = d.items.filter((m) => m.advice);
  const withModels = d.sources.filter((s) => s.count > 0);

  const cols: Col<Model>[] = [
    { id: "pick", label: "", width: "32px", render: (m) => <Check on={checked.has(m.id)} onChange={() => checked.toggle(m.id)} label={`Select ${m.name}`} /> },
    { id: "name", label: "Model", sort: (a, b) => a.name.localeCompare(b.name), render: (m) => <span className="lib-name"><b><Link to={href("cleanup", "models", { model: m.id })}>{m.name}</Link></b><small className="mono">{m.shown_path}</small>
      <span className="lib-tags">{m.big && <Tag tone="red">10 GB+</Tag>}{m.duplicate && <Tag tone="amber">Duplicate</Tag>}{m.format === "MLX" && <Tag>MLX</Tag>}{m.advice && <Tag tone="blue">Move off disk</Tag>}{m.linked_to && <Tag tone="blue">On drive</Tag>}</span></span> },
    { id: "src", label: "Source", render: (m) => <span className="dim">{m.source_label}</span> },
    { id: "size", label: "Size", align: "right", sort: (a, b) => a.bytes - b.bytes, render: (m) => <span className="num">{bytes(m.bytes)}</span> },
    { id: "used", label: "Last used", align: "right", sort: (a, b) => (b.days_unused ?? 0) - (a.days_unused ?? 0), render: (m) => <span className="dim num">{since(m.last_used, "Unknown")}</span> },
  ];
  const views: { id: View; label: string; v: string }[] = [
    { id: "all", label: "All models", v: bytes(d.total_bytes) }, { id: "dups", label: "Duplicates", v: bytes(d.duplicate_reclaim) }, { id: "move", label: "Move off this disk", v: bytes(suggested.reduce((a, m) => a + m.local_bytes, 0)) },
    ...d.sources.map((s) => ({ id: s.id, label: s.label, v: s.count ? bytes(s.bytes) : "None" })),
  ];
  const addFolder = () => { const p = newFolder.trim(); if (p && !folders.includes(p)) setFolders([...folders, p]); setNewFolder(""); };

  return <>
    <Card pad><div className="lib-sum">
      <div><span className="fig">{bytes(d.total_bytes)}</span> <span className="dim">used by AI models and caches on this disk</span></div>
      {d.duplicate_reclaim > 0 && <Tag tone="amber">{bytes(d.duplicate_reclaim)} in duplicates</Tag>}
    </div>
      <div className="lib-ink"><Meter parts={withModels.map((s, i) => ({ id: s.id, label: s.label, value: s.bytes, shade: SHADE[i % SHADE.length] }))} /></div>
      <div className="lib-legend">{withModels.map((s, i) => <span key={s.id}><i style={{ opacity: SHADE[i % SHADE.length] }} />{s.label} <b>{bytes(s.bytes)}</b></span>)}</div>
    </Card>
    {d.missing_folders.length > 0 && <div className="sample" role="note">Not found: {d.missing_folders.map(tilde).join(", ")}.</div>}
    <div className="lib-two">
      <nav className="lib-rail" aria-label="Model sources">
        {views.map((v) => <button key={v.id} className={view === v.id ? "on" : ""} aria-current={view === v.id ? "true" : undefined} onClick={() => setView(v.id)}><span>{v.label}</span><span className="dim num">{v.v}</span></button>)}
        <div className="lib-rail-h">Your folders</div>
        {folders.map((f) => <div key={f} className="lib-folder"><span className="mono" title={f}>{tilde(f)}</span><button aria-label={`Stop scanning ${f}`} onClick={() => setFolders(folders.filter((x) => x !== f))}>×</button></div>)}
        <form onSubmit={(e) => { e.preventDefault(); addFolder(); }} className="lib-add"><input className="search" placeholder="/path/to/models" aria-label="Folder to scan for models" value={newFolder} onChange={(e) => setNewFolder(e.target.value)} /><Btn icon="plus" onClick={addFolder} disabled={!newFolder.trim()}>Add</Btn></form>
      </nav>
      <div className="lib-main">
        <div className="lib-bar"><SearchBox value={q} onChange={setQ} label="Search names and paths" /><span className="dim">{!d.ollama.installed && "Ollama is not installed here. "}Checked: Ollama, LM Studio, Hugging Face (including MLX), llama.cpp, ComfyUI, Whisper, Jan and GPT4All.</span></div>
        <Card>{d.items.length === 0 ? <p className="empty">No local models found. Add a folder if yours live somewhere else.</p> : rows.length === 0 ? <p className="empty">Nothing matches. Try another source or clear the search.</p>
          : <Table cols={cols} rows={rows} rowKey={(m) => m.id} onRow={(m) => setOpen(m.id)} selected={cur?.id ?? null} />}</Card>
        <div className="lib-sel"><span className="dim">{picked.length ? `${plural(picked.length, "model")} selected · ${bytes(picked.reduce((a, m) => a + m.local_bytes, 0))}` : `${plural(rows.length, "item")} · ${bytes(rows.reduce((a, m) => a + m.local_bytes, 0))}`}</span>
          <Btn icon="trash" primary disabled={!picked.length || act.busy} onClick={() => act.review({ ids: picked.map((m) => m.id), extra: folders })}>Review removal of {picked.length}</Btn></div>
      </div>
    </div>
    <Drawer open={!!open && !cur} onClose={() => setOpen(null)} title="Not found"><p className="dim">This model is not on this Mac now.</p></Drawer>
    <Drawer open={!!cur} onClose={() => setOpen(null)} title={cur?.name}>{cur && <Inspector key={cur.id} m={cur} all={d.items} drives={d.drives} folders={folders} act={act} reload={reload} />}</Drawer>
    <ActionUI a={act} title={(o) => `Remove ${plural(o.items.length, "model")}?`} confirm={(o) => `Remove ${bytes(o.bytes)}`}
      extra={act.plan?.out.items.some((i) => i.command) ? <p className="lib-note">Ollama models are removed with <code>ollama rm</code>, which keeps layers other models share. They cannot be put back from the Trash; pull them again instead.</p> : null} />
  </>;
}

function note(m: Model): string {
  if (m.ollama_tag) return "Removed with ollama rm, which keeps layers other models still share. You can pull it again later.";
  if (m.linked_to) return "This model lives on another drive. A link keeps every tool finding it here. Connect the drive before you use it.";
  if (m.duplicate) return `Another file has the same size and content. Keep one and remove the other to get ${bytes(m.bytes)} back.`;
  if (m.source === "huggingface") return "Downloaded from Hugging Face. It downloads again the next time something asks for it.";
  return "Check before you remove it. If you trained or fine-tuned this model, nothing else has a copy.";
}

function Inspector({ m, all, drives, folders, act, reload }: { m: Model; all: Model[]; drives: Drive[]; folders: string[]; act: ReturnType<typeof useAction>; reload: () => void }) {
  const [dest, setDest] = useState(drives[0]?.path ?? "");
  const [plan, setPlan] = useState<{ p: MovePlan; sample: boolean } | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [forGood, setForGood] = useState(true);
  const twins = m.duplicate_of.map((p) => all.find((x) => x.path === p)).filter(Boolean) as Model[];
  const sampleMove = (): MovePlan => ({ confirm: false, ok: true, from: m.path, to: `${dest}/${m.name}`, bytes: m.local_bytes, dest_free: 820e9, problems: [], done: false, error: null, original_in_trash: false });
  const preview = async () => { setBusy(true); setMsg(null); setForGood(true); try { const r = await call<MovePlan>("library", "models_move", { id: m.id, dest, extra: folders, confirm: false }, sampleMove); setPlan({ p: r.data, sample: r.sample }); } catch (e) { setMsg(String(e)); } finally { setBusy(false); } };
  const go = async () => {
    if (!plan) return; setBusy(true);
    try {
      if (plan.sample) setMsg("Sample data: nothing was moved.");
      else { const r = await call<MovePlan>("library", "models_move", { id: m.id, dest, extra: folders, permanent: forGood, confirm: true }, sampleMove); setMsg(r.data.done ? `Moved to ${tilde(r.data.to)}. A link stays at the old path.` : r.data.error ?? r.data.problems.join(" ")); if (r.data.done) reload(); }
      setPlan(null);
    } catch (e) { setMsg(String(e)); } finally { setBusy(false); }
  };
  return <>
    <div className="lib-tags">{m.big && <Tag tone="red">10 GB+</Tag>}{m.duplicate && <Tag tone="amber">Duplicate</Tag>}{m.linked_to ? <Tag tone="blue">On drive</Tag> : <Tag tone="green">On this disk</Tag>}<Tag>{m.source_label}</Tag><Tag>{m.format}</Tag></div>
    <dl className="kv"><dt>Size</dt><dd>{bytes(m.bytes)}</dd><dt>Where</dt><dd className="mono">{m.shown_path}</dd><dt>Last used</dt><dd>{since(m.last_used, "Unknown")}</dd><dt>Last changed</dt><dd>{since(m.modified, "Unknown")}</dd>{m.linked_to && <><dt>Stored on</dt><dd className="mono">{m.linked_to}</dd></>}</dl>
    {m.advice && <p className="lib-note"><b>Suggestion.</b> {m.advice}</p>}
    {twins.length > 0 && <><b>Same content as</b><ul className="lib-list">{twins.map((t) => <li key={t.id}><span className="grow"><b><Link to={href("cleanup", "models", { model: t.id })}>{t.name}</Link></b><small className="mono dim">{t.shown_path}</small></span><Tag>{t.source_label}</Tag><span className="num">{bytes(t.bytes)}</span></li>)}</ul></>}
    <p className="lib-note">{note(m)}</p>
    {!m.linked_to && <div className="lib-stack"><Btn icon="trash" primary disabled={act.busy} onClick={() => act.review({ ids: [m.id], extra: folders })}>{m.ollama_tag ? `Review ollama rm · ${bytes(m.bytes)}` : `Review removal · ${bytes(m.bytes)}`}</Btn></div>}
    {m.can_move && <div className="lib-move"><b>Move to a drive</b><p className="dim">Copies the model, checks the copy, removes the original and leaves a link, so every tool still finds it.</p>
      {drives.length > 0 && <select className="search" aria-label="Drive" value={drives.some((x) => x.path === dest) ? dest : ""} onChange={(e) => { setDest(e.target.value); setPlan(null); }}><option value="" disabled>Pick a drive</option>{drives.map((x) => <option key={x.path} value={x.path}>{x.name} · {bytes(x.free)} free</option>)}</select>}
      <input className="search" placeholder="/Volumes/Archive/models" aria-label="Folder to move the model into" value={dest} onChange={(e) => { setDest(e.target.value); setPlan(null); }} />
      <Btn icon="scan" disabled={!dest || busy} onClick={preview}>Check the move</Btn>
      {plan && <div className="lib-plan"><p><b>{plan.p.ok ? `Ready: ${bytes(plan.p.bytes)} to ${tilde(plan.p.to)}` : "Cannot move yet"}</b>{plan.p.dest_free != null && <span className="dim"> · {bytes(plan.p.dest_free)} free there</span>}</p>
        {plan.p.problems.map((p) => <p key={p} className="lib-warn">{p}</p>)}{plan.sample && <p className="lib-note">Sample data: confirming moves nothing.</p>}
        <HowToRemove permanent={forGood} onChange={setForGood} />
        <Btn icon="trash" primary disabled={!plan.p.ok || busy} onClick={go}>{forGood ? "Copy, then delete the original permanently" : "Copy, then move the original to the Trash"}</Btn></div>}
      {msg && <p className="lib-note" role="status">{msg}</p>}</div>}
  </>;
}

