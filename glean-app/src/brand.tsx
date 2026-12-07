// Afterward brand mark (brand/logos) and the logos of the tools the app reads (assets from the Swift app).
import { useId } from "react";

/** The Afterward monogram. Gradient and cyan read on both light and dark. */
export const Mark = ({ size = 24 }: { size?: number }) => {
  const id = useId(); // each mark has its own gradient, so a hidden one cannot blank the others
  return (
  <svg width={size} height={size} viewBox="20 18 84 84" aria-hidden="true" style={{ flex: "none" }}>
    <defs><linearGradient id={id} x1="22" y1="20" x2="98" y2="100" gradientUnits="userSpaceOnUse"><stop offset="0" stopColor="#4F46E5" /><stop offset=".55" stopColor="#7C3AED" /><stop offset="1" stopColor="#06B6D4" /></linearGradient></defs>
    <path d="M22 100L48 20H61L35 100H22Z" fill="#06B6D4" fillOpacity=".35" />
    <path d="M42 100L68 20H82.5L102 100H86.5L75.5 55L57 100H42Z" fill={`url(#${id})`} />
    <circle cx="79.5" cy="87" r="7.5" fill="#06B6D4" />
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
