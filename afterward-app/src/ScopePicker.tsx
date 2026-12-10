// The sidebar's agent picker: choose one agent to focus the Cost and Sessions pages, or all of them.
import { useEffect, useId, useRef, useState } from "react";
import { ToolLogo } from "./brand";
import { Ico } from "./icons";
import { useScope } from "./scope";
import { loadTools, type ToolRow } from "./screens/agents/data";

export function ScopePicker() {
  const [scope, setScope] = useScope();
  const [open, setOpen] = useState(false);
  const [tools, setTools] = useState<ToolRow[] | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const list = useId();

  // Detecting agents is not free, so it waits until the menu is first opened (or a choice has to be named).
  useEffect(() => {
    if (tools || !(open || scope)) return;
    let live = true;
    loadTools().then((r) => live && setTools(r.data.tools)).catch(() => live && setTools([]));
    return () => { live = false; };
  }, [open, scope, tools]);

  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { setOpen(false); box.current?.querySelector("button")?.focus(); } };
    document.addEventListener("mousedown", away); document.addEventListener("keydown", key);
    return () => { document.removeEventListener("mousedown", away); document.removeEventListener("keydown", key); };
  }, [open]);

  const current = tools?.find((t) => t.id === scope);
  const label = scope ? current?.name ?? scope : "All agents";
  const choose = (id: string) => { setScope(id); setOpen(false); box.current?.querySelector("button")?.focus(); };

  return (
    <div className="sb-pickwrap" ref={box}>
      <button type="button" className="sb-pick" aria-haspopup="listbox" aria-expanded={open} aria-controls={open ? list : undefined}
        title="Choose which agent Cost and Sessions show" onClick={() => setOpen((o) => !o)}>
        <Mark id={scope} name={label} /><span className="sb-pick-l">{label}</span><em aria-hidden="true">⇅</em>
      </button>
      {open && (
        <div className="sb-menu" id={list} role="listbox" aria-label="Agent">
          <Option on={!scope} onPick={() => choose("")} lead={<Mark id="" name="" />}>All agents</Option>
          {tools === null && <p className="sb-menu-note faint">Looking for agents…</p>}
          {tools?.map((t) => <Option key={t.id} on={scope === t.id} onPick={() => choose(t.id)} lead={<Mark id={t.id} name={t.name} />}>{t.name}</Option>)}
          {tools && tools.length === 0 && <p className="sb-menu-note faint">No agents found on this Mac.</p>}
        </div>
      )}
    </div>
  );
}

function Option({ on, onPick, lead, children }: { on: boolean; onPick: () => void; lead: React.ReactNode; children: React.ReactNode }) {
  return <button type="button" role="option" aria-selected={on} className={"sb-opt" + (on ? " on" : "")} onClick={onPick}>{lead}<span className="sb-opt-l">{children}</span>{on && <Ico name="check" size={14} />}</button>;
}

const Mark = ({ id, name }: { id: string; name: string }) => <span className="sb-mark">{id ? <ToolLogo id={id} name={name} size={16} /> : <i />}</span>;
