// The Trash: what is in it, and emptying it. Moving things to the Trash does not give the space back until it is emptied.
// Emptying deletes for good, so it follows the review drawer's rules: a dry run first, the exact list, then one clear question.
import { useEffect, useState } from "react";
import { Loading } from "../../brand";
import { call } from "../../api";
import { ago, bytes } from "../../format";
import { Btn, Card, CardHead, Drawer, Table, useLoad } from "../../kit";
import { sampleEmptied, samplePlanTrash, sampleTrash } from "./samples";
import type { TrashEmptied, TrashItem, TrashScan } from "./types";
import { Check, Notice, useAction } from "./ui";

const OLD_DAYS = 30;
type How = "old" | "pick" | "all";
const items = (n: number) => `${n} item${n === 1 ? "" : "s"}`;

export function TrashCard({ onChanged }: { onChanged: () => void }) {
  const t = useLoad(() => call<TrashScan>("disk", "trash", null, sampleTrash));
  const [open, setOpen] = useState(false);
  const s = t.data;
  return (
    <Card pad>
      <CardHead title="Trash" right={s?.readable && s.count ? bytes(s.bytes) : undefined} />
      {t.loading && !s ? <p className="dim">Looking in the Trash…</p>
        : t.error ? <Notice tone="warn">{t.error}</Notice>
        : s && !s.readable ? <Notice tone="warn">{s.why}</Notice>
        : s && s.count === 0 ? <p className="dim">The Trash is empty.</p>
        : s && <>
          <p className="dim">{items(s.count)} you moved to the Trash {s.count === 1 ? "is" : "are"} still using {bytes(s.bytes)}. Moving something to the Trash does not free the space until the Trash is emptied.
            {s.old_count > 0 && ` ${bytes(s.old_bytes)} of it has been there more than ${OLD_DAYS} days.`}</p>
          <div className="acts"><Btn icon="trash" onClick={() => setOpen(true)}>Review the Trash</Btn></div>
        </>}
      {s && <TrashDrawer open={open} s={s} onClose={() => setOpen(false)} onDone={() => { t.reload(); onChanged(); }} />}
    </Card>
  );
}

function TrashDrawer({ open, s, onClose, onDone }: { open: boolean; s: TrashScan; onClose: () => void; onDone: () => void }) {
  const [how, setHow] = useState<How>("old");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [ask, setAsk] = useState(false);
  const [done, setDone] = useState<TrashEmptied | null>(null);
  const { error, busy, act } = useAction();
  // Each time it opens: the shortcut that fits what is there, nothing ticked, nothing asked yet.
  useEffect(() => { if (open) { setHow(s.old_count > 0 ? "old" : "pick"); setPicked(new Set()); setAsk(false); setDone(null); } }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  const args = how === "old" ? { older_than_days: OLD_DAYS } : how === "all" ? { all: true } : { names: [...picked] };
  const ready = how !== "pick" || picked.size > 0;
  const key = JSON.stringify(args);
  useEffect(() => setAsk(false), [key]);
  const plan = useLoad(
    () => ready
      ? call<{ dry_run: boolean; plan: { count: number; bytes: number; items: TrashItem[] } }>("disk", "empty_trash", { ...args, confirm: false }, () => samplePlanTrash(s, args))
      : Promise.resolve({ data: null as never, sample: false }),
    [key, open],
  );
  const p = ready ? plan.data?.plan : undefined;
  const close = () => { if (done) onDone(); onClose(); };
  const empty = async () => {
    setAsk(false);
    const r = await act<{ emptied: TrashEmptied }>("empty", "disk", "empty_trash", { ...args, confirm: true }, () => ({ emptied: sampleEmptied(p) }));
    if (r) setDone(r.emptied);
  };
  const tick = (name: string, on: boolean) => setPicked((cur) => { const n = new Set(cur); if (on) n.add(name); else n.delete(name); return n; });

  return (
    <Drawer open={open} onClose={close} title="Empty the Trash">
      {done ? <>
        <div className="summary"><b className="fig">{bytes(done.bytes)}</b><span className="dim">freed · {items(done.count)} deleted for good</span></div>
        {done.failed.length > 0 && <Notice tone="warn"><b>{done.failed.length} could not be deleted</b><ul className="plain">{done.failed.slice(0, 8).map((f) => <li key={f}>{f}</li>)}</ul></Notice>}
        <div className="acts end"><Btn primary onClick={close}>Done</Btn></div>
      </> : <>
        <p className="dim">Everything here was already moved to the Trash by you or by Afterward. Emptying it deletes it for good: it cannot be put back. Nothing is deleted until you confirm.</p>
        <fieldset className="rm-how">
          <legend className="sr">What to delete</legend>
          <label className={how === "old" ? "on" : ""}><input type="radio" name="tr-how" checked={how === "old"} disabled={s.old_count === 0} onChange={() => setHow("old")} />
            <span><b>Older than {OLD_DAYS} days</b><small>{s.old_count ? `${items(s.old_count)}, ${bytes(s.old_bytes)}. Recent things stay in case you change your mind.` : "Nothing has been in the Trash that long."}</small></span></label>
          <label className={how === "pick" ? "on" : ""}><input type="radio" name="tr-how" checked={how === "pick"} onChange={() => setHow("pick")} />
            <span><b>Choose what to delete</b><small>Tick the items below. The {s.items.length} largest are listed.</small></span></label>
          <label className={how === "all" ? "on danger" : ""}><input type="radio" name="tr-how" checked={how === "all"} onChange={() => setHow("all")} />
            <span><b>Everything</b><small>{items(s.count)}, {bytes(s.bytes)}.</small></span></label>
        </fieldset>
        {how === "pick" && <Table rows={s.items} rowKey={(r) => r.name} empty="The Trash is empty." cols={[
          { id: "c", label: "", width: "32px", render: (r) => <Check on={picked.has(r.name)} label={`Delete ${r.name}`} onChange={(v) => tick(r.name, v)} /> },
          { id: "n", label: "Name", render: (r) => <div className="cell"><b className="trunc">{r.name}</b><small className="faint">{r.dir ? "Folder" : "File"}{r.changed ? `, changed ${ago(r.changed)}` : ""}</small></div> },
          { id: "s", label: "Size", align: "right", render: (r) => <b>{bytes(r.bytes)}</b> },
        ]} />}
        {ready && (plan.loading && !p ? <Loading compact label="Working out exactly what would go…" /> : plan.error ? <Notice tone="warn">{plan.error}</Notice> : p && <>
          <div className="summary"><b className="fig">{bytes(p.bytes)}</b><span className="dim">{items(p.count)} would be deleted for good</span></div>
          {how !== "pick" && p.items.length > 0 && <details className="paths"><summary>Show what goes</summary>
            <ul className="plain">{p.items.slice(0, 40).map((i) => <li key={i.name} className="small"><span className="trunc">{i.name}</span> <span className="faint">{bytes(i.bytes)}</span></li>)}</ul>
            {p.items.length > 40 && <small className="faint">and {p.items.length - 40} more</small>}</details>}
        </>)}
        {error && <Notice tone="warn">{error}</Notice>}
        <div className={"rm-bar" + (ask ? " ask" : "")} role={ask ? "alertdialog" : undefined} aria-label={ask ? "Delete for good?" : undefined}>
          {ask && p ? <>
            <div className="grow"><b>Delete {bytes(p.bytes)} for good?</b><small>{items(p.count)}. This cannot be undone and the Trash cannot give them back.</small></div>
            <Btn onClick={() => setAsk(false)}>Cancel</Btn><Btn danger icon="trash" disabled={!!busy} onClick={empty}>Delete permanently</Btn>
          </> : <>
            <span className="grow" /><Btn onClick={close}>Close</Btn>
            <Btn danger icon="trash" disabled={!p || p.count === 0 || plan.loading || !!busy} onClick={() => setAsk(true)}>{p && p.count ? `Delete ${bytes(p.bytes)} permanently` : "Nothing to delete"}</Btn>
          </>}
        </div>
      </>}
    </Drawer>
  );
}
