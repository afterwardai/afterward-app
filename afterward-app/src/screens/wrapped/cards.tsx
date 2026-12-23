// The story cards. Each is one SVG poster, so what is on screen is exactly what gets saved as a picture.
// One solid brand colour per card, and one shape everywhere: the slant of the Afterward mark.
// Posters keep their colours in light and dark, so a shared picture always looks the same.
import { createContext, useContext, type CSSProperties, type ReactNode } from "react";
import { ECHO, RIBBON, STROKE } from "../../brand";
import { bytes, tokens } from "../../format";
import { clip, dayName, duration, hourName, money, monthName, num, shortMonth, weekday, wrapText } from "./format";
import type { Month, Share, Show } from "./types";

export const WIDTH = 1080;
export const HEIGHT = 1350;
const L = 80;
const R = WIDTH - L;
const W = R - L;
/** How far the mark leans for each unit of height. */
const LEAN = 26 / 80;

const INDIGO = "#4F46E5", VIOLET = "#7C3AED", CYAN = "#06B6D4", INK = "#0E0E10", PAPER = "#F7F7F4";

export interface Theme { bg: string; fg: string; soft: string; accent: string; track: string }
const THEMES = {
  ink: { bg: INK, fg: PAPER, soft: "#B4B4BE", accent: CYAN, track: "#232329" },
  indigo: { bg: INDIGO, fg: "#FFFFFF", soft: "#DCDDFF", accent: "#7DEBFA", track: "#635BEA" },
  violet: { bg: VIOLET, fg: "#FFFFFF", soft: "#EADDFF", accent: "#7DEBFA", track: "#8B4DF0" },
  cyan: { bg: CYAN, fg: INK, soft: "#07363F", accent: "#FFFFFF", track: "#05A3BD" },
  paper: { bg: PAPER, fg: INK, soft: "#55555A", accent: INDIGO, track: "#E6E6DF" },
} satisfies Record<string, Theme>;

export interface Story { id: string; title: string; theme: Theme; body: ReactNode }

const Colours = createContext<Theme>(THEMES.ink);

const Rise = ({ i, children }: { i: number; children: ReactNode }) => <g className="wr-rise" style={{ "--i": i } as CSSProperties}>{children}</g>;

/** A four-sided shape leaning like the mark. `x` is its bottom left corner. */
function Slab({ x, y, w, h, fill, className, opacity }: { x: number; y: number; w: number; h: number; fill: string; className?: string; opacity?: number }) {
  const lean = h * LEAN;
  return <polygon className={className} fillOpacity={opacity} fill={fill} points={`${x},${y + h} ${x + w},${y + h} ${x + w + lean},${y} ${x + lean},${y}`} />;
}

type Tone = "fg" | "soft" | "accent";
function T({ x = L, y, size = 34, tone = "fg", weight = 400, anchor, big, fill, children }: { x?: number; y: number; size?: number; tone?: Tone; weight?: number; anchor?: "end" | "middle"; big?: boolean; fill?: string; children: ReactNode }) {
  const theme = useContext(Colours);
  return <text x={x} y={y} fontSize={size} fontWeight={weight} textAnchor={anchor} fill={fill ?? theme[tone]} fontFamily={big ? "var(--display)" : "var(--sans)"} letterSpacing={big ? -size * 0.04 : 0}>{children}</text>;
}

/** As large as the words allow. */
const fit = (text: string, max: number, width = W) => Math.min(max, Math.floor((width * 1.72) / Math.max(1, text.length)));

function Hero({ y, value, label, max = 290 }: { y: number; value: string; label: string; max?: number }) {
  return <><Rise i={1}><T x={L - 6} y={y} size={fit(value, max)} weight={800} big>{value}</T></Rise><Rise i={2}><T y={y + 72} size={44} weight={500} tone="soft">{label}</T></Rise></>;
}

/** Named amounts with a slanted bar each, largest first. */
function Bars({ y, rows, step = 110, from = 3 }: { y: number; rows: { name: string; value: string; share: number }[]; step?: number; from?: number }) {
  const theme = useContext(Colours);
  const max = Math.max(...rows.map((r) => r.share), 1e-9);
  const full = W - 26 * LEAN;
  return <>{rows.map((r, n) => (
    <Rise key={`${n}-${r.name}`} i={from + n}>
      <T y={y + n * step} size={38} weight={600}>{clip(r.name, 30)}</T>
      <T x={R} y={y + n * step} size={32} tone="soft" anchor="end">{r.value}</T>
      <Slab x={L} y={y + n * step + 20} w={full} h={26} fill={theme.track} />
      <Slab className="wr-grow" x={L} y={y + n * step + 20} w={Math.max(14, (full * r.share) / max)} h={26} fill={n === 0 ? theme.accent : theme.fg} />
    </Rise>
  ))}</>;
}

/** Large figures side by side, each on its own slant. */
function Figures({ y, items, i }: { y: number; items: [string, string][]; i: number }) {
  const theme = useContext(Colours);
  const col = W / items.length;
  return <Rise i={i}>{items.map(([label, value], n) => (
    <g key={label}>
      <Slab x={L + n * col} y={y - 66} w={9} h={126} fill={theme.accent} />
      <T x={L + n * col + 58} y={y} size={fit(value, 72, col - 80)} weight={800} big>{value}</T>
      <T x={L + n * col + 48} y={y + 52} size={29} tone="soft">{label}</T>
    </g>
  ))}</Rise>;
}

/** One leaning column per value, the tallest in the accent colour. */
function Columns({ y, h, values, labels, i }: { y: number; h: number; values: number[]; labels: [number, string][]; i: number }) {
  const theme = useContext(Colours);
  const max = Math.max(...values, 1e-9), step = (W - h * LEAN) / values.length, top = values.indexOf(Math.max(...values));
  return <Rise i={i}>
    {values.map((v, n) => {
      const tall = Math.max(v > 0 ? 10 : 6, (h * v) / max);
      return <Slab key={n} className="wr-up" x={L + n * step} y={y + h - tall} w={step - 4} h={tall} fill={v <= 0 ? theme.track : n === top ? theme.accent : theme.fg} />;
    })}
    {labels.map(([n, text]) => <T key={n} x={L + n * step + step / 2} y={y + h + 44} size={28} tone="soft" anchor="middle">{text}</T>)}
  </Rise>;
}

/** What the month covers, in words. Empty for a whole month. */
export const coverage = (m: Month) =>
  m.partial && m.logs_from?.startsWith(m.month) ? `Partial month: logs start ${dayName(m.logs_from)}`
    : m.partial ? "Partial month: some logs are gone"
      : m.in_progress ? `So far: through ${dayName(m.counted_through)}` : "";

function change(now: number, before: number, label: string): string {
  if (before <= 0) return "";
  const d = Math.round(((now - before) / before) * 100);
  return d === 0 ? `Level with ${label}` : `${d > 0 ? "Up" : "Down"} ${Math.abs(d)}% on ${label}`;
}

const hidden = (i: number) => `Project ${i + 1}`;
const toolName = (name: string, show: Show) => {
  const mcp = /^mcp__(.+?)__(.+)$/.exec(name);
  // A server's name can name a company or a project.
  return mcp ? (show.projects ? `${mcp[2]} (${mcp[1]})` : "MCP tool") : name;
};
const shareRows = (list: Share[], total: number, n: number) =>
  list.slice(0, n).map((s) => ({ name: s.name, share: s.tokens, value: `${tokens(s.tokens)}  ${Math.round((s.tokens / Math.max(1, total)) * 100)}%` }));

/** The cards this month has something to say on. `before` is the month to compare with, if it is a whole one. */
export function stories(m: Month, before: Month | null, show: Show): Story[] {
  const total = m.tokens.input + m.tokens.output + m.tokens.cache_read + m.tokens.cache_write;
  const prior = before ? before.tokens.input + before.tokens.output + before.tokens.cache_read + before.tokens.cache_write : 0;
  const busiest = m.days.reduce((best, d, i) => (d.tokens > m.days[best].tokens ? i : best), 0);
  const peak = m.hours.indexOf(Math.max(...m.hours));
  const project = (name: string, i: number) => (show.projects ? name : hidden(i));
  const out: Story[] = [];
  const add = (id: string, title: string, theme: Theme, body: ReactNode) => out.push({ id, title, theme, body });
  const name = shortMonth(m.month);
  const nameSize = fit(name, 230);

  add("cover", "Your month", THEMES.ink, <>
    <g className="wr-slide">
      <Slab x={376} y={610} w={170} h={440} fill={CYAN} opacity={0.35} />
      <Slab x={536} y={610} w={190} h={440} fill={INDIGO} />
      <Slab x={726} y={610} w={130} h={440} fill={VIOLET} />
      <circle cx={950} cy={998} r={52} fill={CYAN} />
    </g>
    <Rise i={1}><T x={L - 8} y={330} size={nameSize} weight={800} big>{name}</T></Rise>
    <Rise i={2}><T x={L - 8} y={330 + nameSize * 0.92} size={nameSize} weight={800} big>wrapped</T></Rise>
    <Figures y={1140} i={4} items={total > 0 ? [["sessions", num(m.sessions)], ["active days", num(m.active_days)], ["prompts", num(m.prompts)]] : [["cleanups", num(m.cleanup.runs)], ["reclaimed", bytes(m.cleanup.bytes)]]} />
  </>);

  if (m.agent_seconds >= 60) {
    const day = `${m.month}-${String(busiest + 1).padStart(2, "0")}`;
    add("time", "Time", THEMES.indigo, <>
      <Hero y={420} value={duration(m.agent_seconds)} label="of agents at work (estimate)" />
      <Columns y={590} h={320} i={3} values={m.days.map((d) => d.seconds)} labels={[[0, "1"], [14, "15"], [m.days.length - 1, String(m.days.length)]]} />
      <Figures y={1090} i={4} items={[...(total > 0 ? [["busiest day", dayName(day)] as [string, string]] : []), ["peak hour", hourName(peak)]]} />
      <Rise i={5}><T y={1210} size={25} tone="soft">Pauses over 5 minutes are not counted. Agents side by side each count.</T></Rise>
    </>);
  }

  if (total > 0) {
    const cached = Math.round((m.tokens.cache_read / total) * 100);
    const versus = before ? change(total, prior, shortMonth(before.month)) : "";
    add("spend", "Tokens and cost", THEMES.cyan, <>
      <Hero y={420} value={tokens(total)} label={versus ? `tokens. ${versus}.` : "tokens"} />
      <Rise i={3}>
        <Slab x={-40} y={590} w={1010} h={330} fill={INK} />
        <T x={130} y={785} size={fit(money(m.cost), 190, 760)} weight={800} big fill={CYAN}>{money(m.cost)}</T>
        <T x={120} y={865} size={34} fill={PAPER}>estimated, at API list prices</T>
      </Rise>
      <Figures y={1070} i={4} items={[["read from cache", `${cached}%`], ["saved by cache (est.)", money(m.cache_saved)]]} />
      <Rise i={5}><T y={1210} size={25} tone="soft">A subscription bills differently. This is not an invoice.</T></Rise>
    </>);
  }

  if (m.models.length > 0) {
    const lines = wrapText(m.models[0].name, 18, 2);
    const size = fit(lines.reduce((a, b) => (a.length > b.length ? a : b)), 150);
    add("cast", "Agents and models", THEMES.violet, <>
      <Rise i={1}>{lines.map((line, n) => <T key={n} x={L - 4} y={290 + n * size * 0.95} size={size} weight={800} big>{line}</T>)}</Rise>
      <Rise i={2}><T y={290 + lines.length * size * 0.95 - 30} size={40} weight={500} tone="soft">was your model of the month</T></Rise>
      <Rise i={3}><T y={575} size={30} tone="accent" weight={700}>Agents</T></Rise>
      <Bars y={635} rows={shareRows(m.agents, total, 3)} step={90} from={3} />
      <Rise i={6}><T y={935} size={30} tone="accent" weight={700}>Models</T></Rise>
      <Bars y={995} rows={shareRows(m.models, total, 3)} step={90} from={6} />
    </>);
  }

  if (m.projects.length > 0) add("projects", "Projects", THEMES.paper, <>
    <Rise i={1}><T x={L - 6} y={400} size={260} weight={800} big tone="accent">{num(m.projects.length)}</T></Rise>
    <Rise i={2}><T y={470} size={44} weight={500}>{m.projects.length === 1 ? "project got your attention" : "projects got your attention"}</T></Rise>
    {m.projects.slice(0, 5).map((p, i) => (
      <Rise key={i} i={3 + i}>
        <Slab x={L} y={560 + i * 138} w={74} h={96} fill={i === 0 ? INDIGO : INK} />
        <T x={L + 53} y={627 + i * 138} size={54} weight={800} big anchor="middle" fill={PAPER}>{i + 1}</T>
        <T x={L + 150} y={607 + i * 138} size={i === 0 ? 52 : 42} weight={700} big>{clip(project(p.name, i), i === 0 ? 22 : 28)}</T>
        <T x={L + 150} y={651 + i * 138} size={29} tone="soft">{tokens(p.tokens)} tokens, {Math.round((p.tokens / Math.max(1, total)) * 100)}% of the month</T>
      </Rise>
    ))}
  </>);

  const run = m.longest_run;
  if (run && run.seconds >= 60) {
    const i = m.projects.findIndex((p) => p.name === run.project);
    // A kept month has no prompt text, and a picture has none unless asked.
    const lines = show.prompts && run.prompt ? wrapText(`“${run.prompt}”`, 40, 5) : [];
    const where = show.projects ? clip(run.project, 34) : i >= 0 ? hidden(i) : "";
    add("run", "Longest run", THEMES.ink, <>
      <Hero y={420} value={duration(run.seconds)} label="on one prompt, without you" />
      <Rise i={3}>
        <Slab x={L} y={580} w={14} h={470} fill={CYAN} />
        {lines.length > 0
          ? lines.map((line, n) => <T key={n} x={L + 180 - n * 14} y={680 + n * 70} size={44} weight={500}>{line}</T>)
          : <><T x={L + 180} y={780} size={64} weight={800} big>{run.prompt ? "Prompt kept" : "Prompt no longer"}</T><T x={L + 156} y={852} size={64} weight={800} big>{run.prompt ? "private" : "on this Mac"}</T></>}
      </Rise>
      <Rise i={4}><T y={1135} size={40} weight={700}>{weekday(run.date)}</T>{where && <T y={1185} size={34} tone="soft">{where}</T>}</Rise>
      <Rise i={5}><T x={R} y={1185} size={25} tone="soft" anchor="end">Time is an estimate.</T></Rise>
    </>);
  }

  if (m.tool_calls > 0) {
    const worked = 100 - (m.tool_errors / m.tool_calls) * 100;
    add("tools", "Tools", THEMES.indigo, <>
      <Hero y={420} value={num(m.tool_calls)} label="tool calls" />
      <Bars y={590} rows={m.tools.slice(0, 4).map((t) => ({ name: toolName(t.name, show), share: t.calls, value: num(t.calls) }))} step={112} />
      <Figures y={1130} i={7} items={[["worked", `${worked.toFixed(1)}%`], ["failed", num(m.tool_errors)]]} />
    </>);
  }

  const c = m.context;
  if (c.peak_tokens > 0) add("context", "Context", THEMES.cyan, <>
    <Hero y={420} value={tokens(c.start_tokens)} label="tokens carried before the first answer" />
    <Figures y={660} i={3} items={[["largest request", tokens(c.peak_tokens)], ["times compacted", num(c.compactions)]]} />
    {c.heaviest_tool && <Rise i={4}>
      <Slab x={-60} y={800} w={1070} h={330} fill={INK} />
      <T x={140} y={880} size={32} fill={PAPER}>Most tool output came from</T>
      <T x={130} y={985} size={fit(toolName(c.heaviest_tool, show), 100, 720)} weight={800} big fill={PAPER}>{clip(toolName(c.heaviest_tool, show), 22)}</T>
      <Slab x={120} y={1022} w={760} h={30} fill="#2C2C33" />
      <Slab className="wr-grow" x={120} y={1022} w={760 * c.heaviest_share} h={30} fill={CYAN} />
      <T x={110} y={1100} size={30} fill={CYAN}>{Math.round(c.heaviest_share * 100)}% of everything your tools returned</T>
    </Rise>}
    <Rise i={5}><T y={1210} size={25} tone="soft">Typical (median) session. Sizes are estimates from the logs.</T></Rise>
  </>);

  const k = m.cleanup;
  if (k.runs > 0) add("cleanup", "Cleanup", THEMES.violet, <>
    <Hero y={420} value={bytes(k.bytes)} label={`cleared in ${num(k.runs)} ${k.runs === 1 ? "cleanup" : "cleanups"}`} />
    <Bars y={590} rows={k.kinds.slice(0, 4).map((x) => ({ name: x.name[0].toUpperCase() + x.name.slice(1), share: x.bytes, value: bytes(x.bytes) }))} step={112} />
    {k.best_day && <Figures y={1100} i={7} items={[["biggest day", dayName(k.best_day)], ["cleared that day", bytes(k.best_day_bytes)]]} />}
    <Rise i={8}><T y={1210} size={25} tone="soft">What went to the Trash frees space when you empty it.</T></Rise>
  </>);

  const recap: [string, string][] = [
    ...(m.agent_seconds >= 60 ? [["agent time (est.)", duration(m.agent_seconds)]] as [string, string][] : []),
    ...(total > 0 ? [["tokens", tokens(total)], ["cost (est.)", money(m.cost)], ["sessions", num(m.sessions)]] as [string, string][] : []),
    ...(k.runs > 0 ? [["cleared", bytes(k.bytes)]] as [string, string][] : []),
    ...(total > 0 ? [["active days", num(m.active_days)]] as [string, string][] : []),
  ];
  const tops: [string, string][] = [
    ...(m.models[0] ? [["top model", clip(m.models[0].name, 26)]] as [string, string][] : []),
    ...(m.projects[0] ? [["top project", clip(project(m.projects[0].name, 0), 26)]] as [string, string][] : []),
  ];
  add("recap", "Recap", THEMES.ink, <>
    <Rise i={1}><T x={L - 4} y={300} size={fit(monthName(m.month), 120)} weight={800} big>{monthName(m.month)}</T></Rise>
    {recap.map(([label, value], n) => {
      const x = L + (n % 2) * (W / 2), y = 390 + Math.floor(n / 2) * 200, fill = [INDIGO, VIOLET, CYAN, "#232329", "#232329", INDIGO][n];
      const ink = fill === CYAN ? INK : PAPER;
      return <Rise key={label} i={2 + n}>
        <Slab x={x} y={y} w={W / 2 - 74} h={180} fill={fill} />
        <T x={x + 56} y={y + 98} size={fit(value, 78, W / 2 - 110)} weight={800} big fill={ink}>{value}</T>
        <T x={x + 40} y={y + 146} size={28} fill={ink}>{label}</T>
      </Rise>;
    })}
    {tops.map(([label, value], n) => (
      <Rise key={label} i={8 + n}>
        <T y={1060 + n * 112} size={28} tone="soft">{label}</T>
        <T y={1108 + n * 112} size={48} weight={800} big>{value}</T>
      </Rise>
    ))}
  </>);
  return out;
}

export function CardArt({ month, story, svgRef }: { month: Month; story: Story; svgRef?: (el: SVGSVGElement | null) => void }) {
  const note = coverage(month);
  const theme = story.theme;
  return (
    <svg ref={svgRef} className="wr-svg" viewBox={`0 0 ${WIDTH} ${HEIGHT}`} width={WIDTH} height={HEIGHT} xmlns="http://www.w3.org/2000/svg" role="img" aria-label={`${story.title}, ${monthName(month.month)}`}>
      <Colours.Provider value={theme}>
        <rect width={WIDTH} height={HEIGHT} fill={theme.bg} />
        {story.body}
        <T y={112} size={36} weight={700}>{story.title}</T>
        <T x={R} y={112} size={30} tone="soft" anchor="end">{monthName(month.month)}</T>
        <g transform="translate(80 1263) scale(.88) translate(-7.5 -12)" fill="none" stroke={theme.fg} strokeWidth={STROKE} strokeLinecap="round" strokeLinejoin="round">
          <path d={ECHO} strokeOpacity=".45" />
          <path d={RIBBON} />
          <circle cx="36.5" cy="47.5" r="4.2" fill={theme.fg} stroke="none" />
        </g>
        <T x={134} y={1292} size={30} weight={700}>Afterward</T>
        {note && <T x={R} y={1292} size={26} tone="soft" anchor="end">{note}</T>}
      </Colours.Provider>
    </svg>
  );
}
