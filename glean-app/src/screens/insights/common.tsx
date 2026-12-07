import { useState, type ReactNode } from "react";
import { Card, Seg } from "../../kit";
import { Ico, iconFor } from "../../icons";
import { area } from "../../nav";
import { Spark } from "../../Spark";
import { Delta } from "./charts";
import type { Kpi } from "./types";

/** Title and subtitle come from nav.ts so the page and the sidebar always agree. */
export const meta = (page: string) => { const p = area("insights").pages.find((x) => x.id === page)!; return { title: p.label, subtitle: p.subtitle }; };

export type Go = (area: string, page?: string) => void;

export function useDays(initial: number, options: number[]) {
  const [days, setDays] = useState(initial);
  const control = <Seg value={String(days)} onChange={(v) => setDays(+v)} options={options.map((d) => ({ id: String(d), label: `${d} days` }))} />;
  return [days, control] as const;
}

export interface Tile { label: string; value: ReactNode; note?: ReactNode; change?: { change: number | null; good: boolean | null }; series?: number[] | null; onClick?: () => void }

/** A row of numbers with optional change against the period before and a neutral sparkline. */
export function Tiles({ tiles }: { tiles: Tile[] }) {
  return (
    <div className="in-tiles">
      {tiles.map((t) => {
        const body = <>
          <span className="faint with-ico"><Ico name={iconFor(t.label)} size={14} />{t.label}</span>
          <span className="fig">{t.value}{t.change && <> <Delta {...t.change} /></>}</span>
          {t.note && <span className="dim in-note">{t.note}</span>}
          {t.series && t.series.length > 1 ? <Spark values={t.series} color="var(--ink-spark)" /> : null}
        </>;
        return <Card key={t.label} className="in-tile">{t.onClick ? <button className="in-tilebtn" onClick={t.onClick}>{body}</button> : <div className="in-tilebody">{body}</div>}</Card>;
      })}
    </div>
  );
}

export const kpiTile = (k: Kpi, value: ReactNode, note?: ReactNode): Tile => ({ label: k.label, value, note, change: { change: k.change, good: k.good }, series: k.series });

/** A card with a title, an optional right-hand note and a body. */
export function Panel({ title, note, children, className = "" }: { title: ReactNode; note?: ReactNode; children: ReactNode; className?: string }) {
  return <Card className={`in-panel ${className}`}><div className="ch"><b className="with-ico"><Ico name={iconFor(title)} />{title}</b>{note && <span className="faint">{note}</span>}</div><div className="in-body">{children}</div></Card>;
}

export const Foot = ({ children }: { children: ReactNode }) => <p className="faint in-foot">{children}</p>;

export function download(filename: string, text: string, mime = "text/csv") {
  const url = URL.createObjectURL(new Blob([text], { type: `${mime};charset=utf-8` }));
  const a = Object.assign(document.createElement("a"), { href: url, download: filename });
  document.body.appendChild(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
