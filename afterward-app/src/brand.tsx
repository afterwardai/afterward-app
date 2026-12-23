// Afterward brand mark (brand/logos) and the logos of the tools the app reads (assets from the Swift app).
import { useId } from "react";

/** The mark's two round strokes on a 64-unit grid, STROKE wide: the echo behind and the A in front. */
export const ECHO = "M14.5 45C17.5 35 22.5 26 27.5 19";
export const RIBBON = "M23.5 45C25.5 36 30.5 26 35.5 19C41.5 26 47.5 36 49.5 45M29.5 35.5H43.5";
export const STROKE = 14;

/** The Afterward mark. Gradient and cyan read on both light and dark. */
export const Mark = ({ size = 24 }: { size?: number }) => {
  const id = useId(); // each mark has its own gradient, so a hidden one cannot blank the others
  return (
  <svg width={size} height={size} viewBox="6 6 52 52" aria-hidden="true" style={{ flex: "none" }}>
    <defs><linearGradient id={id} x1="17.5" y1="13" x2="51.5" y2="49" gradientUnits="userSpaceOnUse"><stop offset="0" stopColor="#4F46E5" /><stop offset=".55" stopColor="#7C3AED" /><stop offset="1" stopColor="#06B6D4" /></linearGradient></defs>
    <g fill="none" strokeWidth={STROKE} strokeLinecap="round" strokeLinejoin="round">
      <path d={ECHO} stroke="#06B6D4" strokeOpacity=".35" />
      <path d={RIBBON} stroke={`url(#${id})`} />
    </g>
    <circle cx="36.5" cy="47.5" r="4.2" fill="#06B6D4" />
  </svg>
  );
};

const FILES = import.meta.glob("./assets/tools/*.png", { eager: true, query: "?url", import: "default" }) as Record<string, string>;
// One-colour marks, tinted with the text colour so they work in light and dark. The rest are full-colour app icons.
const MONO = new Set(["claude", "codex", "gemini", "git", "cursor", "opencode", "pi", "openai", "grok", "ollama"]);

/** Loading state: the breathing mark, what is being read, and a skeleton in the shape of what is coming. */
export function Loading({ label = "Reading this Mac…", compact }: { label?: string; compact?: boolean }) {
  return (
    <div className={compact ? "loading compact" : "loading"} role="status" aria-live="polite">
      <div className="ld-head"><span className="ld-mark"><Mark size={compact ? 22 : 36} /></span><span className="dim">{label}</span></div>
      <div className="ld-skel" aria-hidden="true">
        {!compact && <div className="ld-tiles"><i /><i /><i /><i /></div>}
        <div className="ld-rows">{Array.from({ length: compact ? 3 : 6 }, (_, i) => <div key={i}><i className="sk-dot" /><i style={{ width: `${62 - (i % 3) * 12}%` }} /><i className="sk-end" /></div>)}</div>
      </div>
    </div>
  );
}

/** The tool's own logo, or its first letter when there is none. */
export function ToolLogo({ id, name, size = 20 }: { id: string; name: string; size?: number }) {
  const url = FILES[`./assets/tools/${id}.png`];
  const box = { width: size, height: size };
  if (!url) return <span className="tlogo letter" style={box} aria-hidden="true">{name.slice(0, 1)}</span>;
  if (MONO.has(id)) return <span className="tlogo mono-mark" style={{ ...box, maskImage: `url("${url}")`, WebkitMaskImage: `url("${url}")` }} aria-hidden="true" />;
  return <img className="tlogo" style={box} src={url} alt="" />;
}
