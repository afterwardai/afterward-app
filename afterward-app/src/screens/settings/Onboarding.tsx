import { Loading } from "../../brand";
import { useEffect, useState } from "react";
import { Btn, Tag } from "../../kit";
import { Mark, ToolLogo } from "../../brand";
import { call } from "../../api";
import { sampleRoots, type Root } from "./data";
import { sampleTools, type Detection, type ToolsPage } from "../agents/data";

const POINTS = [
  ["Finds your agents", "Claude Code, Codex, Cursor, Gemini CLI, Goose, Aider, OpenCode, Pi and more, by their commands, apps and data folders."],
  ["Shows what they cost and leave behind", "Sessions, spend, skills, MCP servers and hooks, read from files already on this Mac."],
  ["Asks before it changes anything", "You see the exact list first. Deleting is permanent unless you pick the Trash."],
];

/** First-run flow: welcome, which agents and folders, done. The shell shows it while `settings.first_run` says so, and calls `onDone` at the end. */
export default function Onboarding({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState(0);
  const [tools, setTools] = useState<Detection[] | null>(null);
  const [on, setOn] = useState<Record<string, boolean>>({});
  const [roots, setRoots] = useState<Root[]>([]);
  const [rootOn, setRootOn] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    call<ToolsPage>("agents", "tools", { refresh: true }, sampleTools).then((r) => {
      if (!live) return;
      const all: Detection[] = [...r.data.tools, ...r.data.not_found];
      setTools(all); setOn(Object.fromEntries(all.map((t) => [t.id, t.found])));
    }).catch((e) => live && setErr(String(e)));
    call<Root[]>("settings", "detect_roots", undefined, sampleRoots).then((r) => { if (live) { setRoots(r.data); setRootOn(Object.fromEntries(r.data.map((x) => [x.path, true]))); } });
    return () => { live = false; };
  }, []);

  const found = tools?.filter((t) => t.found) ?? [], missing = tools?.filter((t) => !t.found) ?? [];
  const chosen = tools?.filter((t) => on[t.id]) ?? [];
  const folders = roots.filter((r) => rootOn[r.path]);

  const finish = async () => {
    setBusy(true);
    try {
      await call("settings", "finish_onboarding", { enabled: chosen.map((t) => t.id), roots: folders.map((r) => r.path) }, () => ({}));
      setStep(2); setErr(null);
    } catch (e) { setErr(String(e)); }
    setBusy(false);
  };
  const row = (t: Detection) => (
    <label className="ob-tool" key={t.id}>
      <input type="checkbox" checked={!!on[t.id]} onChange={(e) => setOn({ ...on, [t.id]: e.target.checked })} />
      <ToolLogo id={t.id} name={t.name} size={28} />
      <span className="grow"><b>{t.name}</b><small>{t.found ? (t.evidence + (t.version ? ` · ${t.version}` : "")) : "Not found"}</small></span>
      {t.found ? <Tag tone="green">Detected</Tag> : <Tag>Not found</Tag>}
    </label>);

  return (
    <div className="ob" role="dialog" aria-modal="true" aria-label="Set up Afterward">
      <div className="sb-brand ob-brand"><Mark size={32} />Afterward</div>
      <div className="ob-card card">
        <div className="ob-dots" role="img" aria-label={`Step ${step + 1} of 3`}>{[0, 1, 2].map((i) => <i key={i} className={i === step ? "on" : ""} />)}</div>
        {step === 0 && <>
          <h1 className="lead">Keep your Mac and your coding agents tidy</h1>
          <ul className="ob-points">{POINTS.map(([t, d]) => <li key={t}><b>{t}</b><span className="dim">{d}</span></li>)}</ul>
          <div className="ob-act"><Btn primary onClick={() => setStep(1)}>Continue</Btn></div>
        </>}
        {step === 1 && <>
          <h1 className="lead ob-h">Which agents do you use?</h1>
          <p className="dim">We found these on this Mac. Turn off any you want us to ignore.</p>
          {!tools && !err && <Loading compact label="Looking for agents…" />}
          <div className="ob-list">
            {found.length === 0 && tools && <p className="dim">No agents found yet. You can install one and look again from Agents.</p>}
            {found.map(row)}
            {missing.length > 0 && <details><summary className="dim">{missing.length} not found</summary>{missing.map(row)}</details>}
          </div>
          {roots.length > 0 && <div className="ob-list"><b>Project folders</b>
            {roots.map((r) => <label className="ob-tool" key={r.path}><input type="checkbox" checked={!!rootOn[r.path]} onChange={(e) => setRootOn({ ...rootOn, [r.path]: e.target.checked })} />
              <span className="grow"><b>{r.path.replace(/^\/(Users|home)\/[^/]+/, "~")}</b><small>{r.repos} {r.repos === 1 ? "repo" : "repos"}</small></span></label>)}</div>}
          <p className="dim ob-never"><b>We never touch</b> uncommitted changes, unpushed commits, or a folder an agent has open.</p>
          {err && <div className="sample" role="alert">{err}</div>}
          <div className="ob-act"><Btn onClick={() => setStep(0)}>Back</Btn><Btn primary disabled={busy || !tools} onClick={finish}>{busy ? "Saving…" : "Finish setup"}</Btn></div>
        </>}
        {step === 2 && <>
          <h1 className="lead">You're set</h1>
          <p className="dim">Tracking {chosen.length} agent{chosen.length === 1 ? "" : "s"} and {folders.length} project folder{folders.length === 1 ? "" : "s"}. Change either any time in Settings.</p>
          <ul className="ob-points"><li><b>Nothing is removed without you</b><span className="dim">Cleanup lists what is safe to clear, and you decide.</span></li><li><b>Everything stays on this Mac</b><span className="dim">Afterward reads your logs here and never sends them anywhere.</span></li></ul>
          <div className="ob-act"><Btn primary onClick={onDone}>Open Afterward</Btn></div>
        </>}
      </div>
    </div>
  );
}
