// What a cleanup did: how much went, what that means for the disk, and what can be put back.
// Moving to the Trash frees nothing until it is emptied, and Afterward never empties it.
import { useState } from "react";
import { call } from "../../api";
import { bytes } from "../../format";
import { Btn, Card, CardHead, PageHead, SampleBanner, Tag, useLoad } from "../../kit";
import { sampleStorage } from "./samples";
import type { Outcome, Row, StorageNow } from "./types";
import { Notice, useAction } from "./ui";

const sum = (rows: Row[]) => rows.reduce((a, r) => a + r.bytes, 0);
const what = (r: Row) => (r.action === "purge" ? `${r.paths.length} build folder${r.paths.length === 1 ? "" : "s"}` : r.action === "clear" ? "Cache contents" : "The whole folder");

export function CleanResult({ outcome, onDone }: { outcome: Outcome; onDone: () => void }) {
  const [back, setBack] = useState<Set<string>>(new Set());
  const { busy, error, act } = useAction();
  const storage = useLoad(() => call<StorageNow>("disk", "storage", { hours: 1 }, sampleStorage), [back.size]);
  const failed = new Set(outcome.failures.map((f) => f.id));
  const went = outcome.plan.rows.filter((r) => !r.refused && !failed.has(r.id));
  const restoreId = (row: string) => outcome.restores.find((x) => x.row === row)?.id;
  const trashed = went.filter((r) => !r.permanent && !back.has(r.id)), erased = went.filter((r) => r.permanent);
  const title = !erased.length ? `${bytes(sum(trashed))} moved to the Trash`
    : !trashed.length ? `${bytes(sum(erased))} freed` : `${bytes(sum(erased))} freed, ${bytes(sum(trashed))} in the Trash`;
  const subtitle = !trashed.length ? (erased.length ? "Deleted for good, nothing to put back" : "Everything is back where it was") : "The space comes back when you empty the Trash";
  const putBack = async (r: Row) => {
    const ok = await act(r.id, "disk", "restore", { id: restoreId(r.id), confirm: true }, () => ({ ok: true }));
    if (ok) setBack((b) => new Set(b).add(r.id));
  };
  const disk = storage.data?.disk;
  const share = (n: number) => `${disk?.total ? Math.min(100, (100 * n) / disk.total) : 0}%`;

  return (
    <div className="page">
      <PageHead title={title} subtitle={subtitle}
        actions={<>{trashed.length > 0 && <Btn onClick={() => act("trash", "disk", "show_trash", {}, () => ({ ok: true }))}>Show in Trash</Btn>}<Btn primary onClick={onDone}>Done</Btn></>} />
      {storage.sample && <SampleBanner />}
      {error && <Notice tone="warn">{error}</Notice>}
      {outcome.failures.length > 0 && <Notice tone="warn"><b>{outcome.failures.length} did not go</b><ul className="plain">{outcome.failures.map((f) => <li key={f.id + f.why}>{f.name}: {f.why}</li>)}</ul></Notice>}
      {disk && disk.total > 0 && <Card>
        <div className="cr-disk">
          <div><span><b>Free now</b><span className="mono">{bytes(disk.free)} of {bytes(disk.total)}</span></span>
            <div className="cr-meter" aria-hidden="true"><i style={{ width: share(disk.total - disk.free) }} />{trashed.length > 0 && <i className="gain" style={{ marginLeft: `-${share(Math.min(sum(trashed), disk.total - disk.free))}`, width: share(Math.min(sum(trashed), disk.total - disk.free)) }} />}</div></div>
          {trashed.length > 0 && <div><span><b>After you empty the Trash, about</b><span className="mono">{bytes(Math.min(disk.total, disk.free + sum(trashed)))} of {bytes(disk.total)}</span></span>
            <div className="cr-meter" aria-hidden="true"><i style={{ width: share(Math.max(0, disk.total - disk.free - sum(trashed))) }} /></div></div>}
        </div>
      </Card>}
      <Card>
        <CardHead title={!erased.length ? "What moved" : !trashed.length ? "What was deleted" : "What went"} right={`${went.length - back.size} item${went.length - back.size === 1 ? "" : "s"}`} />
        <div className="cr-rows">
          {went.map((r) => (
            <div className={"row" + (back.has(r.id) ? " cr-back" : "")} key={r.id}>
              <span className="grow"><b>{r.name}</b><small>{back.has(r.id) ? "Put back where it was" : what(r)}</small></span>
              <span className="mono">{bytes(r.bytes)}</span>
              <span className="cr-end">
                {r.permanent ? <Tag>Deleted</Tag> : back.has(r.id) ? <Tag tone="green">Back</Tag>
                  : restoreId(r.id) ? <Btn icon="undo" disabled={busy !== null} onClick={() => putBack(r)}>{busy === r.id ? "Putting back…" : "Put back"}</Btn>
                  : <Tag>In the Trash</Tag>}
              </span>
            </div>
          ))}
        </div>
      </Card>
      {went.some((r) => !r.permanent && !restoreId(r.id)) && <p className="faint note">Build folders and cache contents have no Put back here: your next build recreates them, or use Put Back in the Trash.</p>}
      {outcome.snapshots.length > 0 && <Notice tone="ok">{outcome.snapshots.length} recovery snapshot{outcome.snapshots.length === 1 ? "" : "s"} saved. Find them under Automations, Saved snapshots.</Notice>}
    </div>
  );
}
