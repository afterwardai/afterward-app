// Asks once, after the first cleanup that removed something, for support on GitHub.
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { Mark } from "./brand";
import { bytes } from "./format";
import { Btn } from "./kit";

const ASKED = "support-asked";
const REPO = "https://github.com/afterwardai/afterward-app";
const AFTER_MS = 2500; // long enough to watch the items leave before anything covers them

async function openRepo() {
  if ("__TAURI_INTERNALS__" in window) await (await import("@tauri-apps/api/core")).invoke("open_repo");
  else window.open(REPO, "_blank", "noopener");
}

const STAR = "M12 2l2.9 6.2 6.6.8-4.9 4.6 1.3 6.7L12 17l-5.9 3.3 1.3-6.7L2.5 9l6.6-.8z";
// x of each trailing echo's foot, its width and strength: what has just left.
const TRAIL = [[48, 8, .12], [82, 15, .22], [120, 22, .38]];
// The pieces going on ahead: x, y, side.
const BITS = [[288, 92, 11], [314, 74, 8], [336, 94, 6], [352, 56, 6], [378, 76, 4], [398, 44, 3]];

// Sparks thrown out as the star lands: angle and how far each flies.
const SPARKS = [0, 45, 90, 135, 180, 225, 270, 315].map((turn, i) => [turn, i % 2 ? 26 : 38]);

/** The mark between what was cleared and the star being asked for. The trail is the mark's echo, thinning out. */
const Art = () => (
  <div className="sp-art" aria-hidden="true">
    <svg viewBox="0 0 440 148" preserveAspectRatio="xMidYMid slice">
      <path className="sp-floor" d="M24 116.5H416" />
      {TRAIL.map(([x, w, o], i) => <path key={x} className="sp-trail" style={{ animationDelay: `${i * 70}ms, ${1200 + i * 220}ms` }} strokeWidth={w} strokeOpacity={o} d={`M${x} ${116 - w / 2}c6 -21 17 -39 27 -54`} />)}
      {BITS.map(([x, y, a], i) => <rect key={x} className="sp-bit" style={{ animationDelay: `${250 + i * 60}ms, ${1100 + i * 170}ms` }} x={x} y={y} width={a} height={a} />)}
      <g transform="translate(303 40)">
        <circle className="sp-ring" r="15" />
        {SPARKS.map(([turn, far]) => <g key={turn} transform={`rotate(${turn})`}><rect className="sp-spark" style={{ "--far": `${far}px` } as CSSProperties} x="0" y="-2" width="12" height="4" rx="2" /></g>)}
        <g transform="scale(1.25) translate(-12 -12)"><path className="sp-star" d={STAR} /></g>
      </g>
    </svg>
    <span className="sp-mark"><Mark size={108} /></span>
  </div>
);

export function SupportPrompt() {
  const [open, setOpen] = useState(false);
  const [freed, setFreed] = useState(0);
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    let timer: number | undefined;
    const cleaned = (e: Event) => {
      if (timer !== undefined || localStorage.getItem(ASKED)) return;
      setFreed((e as CustomEvent<number>).detail ?? 0);
      timer = window.setTimeout(() => { localStorage.setItem(ASKED, "1"); setOpen(true); }, AFTER_MS);
    };
    window.addEventListener("afterward:cleaned", cleaned);
    return () => { window.removeEventListener("afterward:cleaned", cleaned); window.clearTimeout(timer); };
  }, []);
  useEffect(() => { if (open) box.current?.showModal(); }, [open]);
  if (!open) return null;
  const close = () => setOpen(false);
  // Escape closes only this, not the drawer behind it.
  return (
    <dialog ref={box} className="modal card support" aria-labelledby="support-title" onClose={close} onKeyDown={(e) => e.stopPropagation()}>
      <Art />
      <div className="sp-body">
        <b id="support-title">{freed > 0 ? <><span className="fig">{bytes(freed)}</span> cleaned up</> : "Your first cleanup is done"}</b>
        <p className="dim">Afterward is free and open source. A star on GitHub helps other people find it.</p>
        <Btn primary onClick={() => { close(); void openRepo(); }}><svg className="sp-btnstar" viewBox="0 0 24 24" aria-hidden="true"><path d={STAR} /></svg>Support Afterward on GitHub</Btn>
        <button className="sp-later" onClick={close}>Not now</button>
      </div>
    </dialog>
  );
}
