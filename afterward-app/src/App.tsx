import { useCallback, useEffect, useRef, useState } from "react";
import { call } from "./api";
import { Mark } from "./brand";
import { Ico } from "./icons";
import Onboarding from "./screens/settings/Onboarding";
import Palette, { usePaletteShortcut } from "./screens/settings/Palette";
import { Today } from "./screens/Today";
import { REGISTRY } from "./screens/registry";
import { AREAS, area } from "./nav";
import { href, navigate, useRoute } from "./links";
import { ActivityDock } from "./activity";
import { ScopePicker } from "./ScopePicker";
import { SupportPrompt } from "./SupportPrompt";

export type Screen = string;

export function App() {
  const route = useRoute();
  // Today's attention items use legacy ids ("agents", "cleanup", "traces").
  const go = useCallback((a: string, p?: string) => navigate(href(a, p)), []);
  const main = useRef<HTMLElement>(null);
  useEffect(() => { main.current?.scrollTo(0, 0); }, [route.area, route.page]);
  const [palette, setPalette] = useState(false);
  const [onboard, setOnboard] = useState(false);
  usePaletteShortcut(() => setPalette((o) => !o));
  useEffect(() => {
    call<boolean>("settings", "first_run").then((r) => !r.sample && setOnboard(!!r.data)).catch(() => {});
    const run = () => setOnboard(true);
    window.addEventListener("afterward:run-setup", run);
    return () => window.removeEventListener("afterward:run-setup", run);
  }, []);
  const cur = area(route.area);
  const Page = route.area === "today" ? null : REGISTRY[`${route.area}/${route.page}`];
  return (
    <div className="shell">
      <Palette open={palette} onClose={() => setPalette(false)} go={(a, p) => { setPalette(false); go(a, p); }} />
      {onboard && <Onboarding onDone={() => setOnboard(false)} />}
      <aside className="sb" data-tauri-drag-region>
        <div className="sb-brand" data-tauri-drag-region><Mark size={22} />Afterward</div>
        <ScopePicker />
        <nav aria-label="Areas">
          {AREAS.map((a) => (
            <div key={a.id}>
              <button className={"ni" + (route.area === a.id ? " on" : "")} onClick={() => go(a.id)} aria-current={route.area === a.id ? "page" : undefined}>
                <Ico name={a.icon} size={17} />{a.label}
              </button>
              {route.area === a.id && a.pages.length > 1 && (
                <div className="sb-sub">{a.pages.map((p) => <button key={p.id} className={route.page === p.id ? "on" : ""} onClick={() => go(a.id, p.id)}>{p.label}</button>)}</div>
              )}
            </div>
          ))}
        </nav>
        <ActivityDock />
      </aside>
      <div className="pg-col">
        {/* The window has no title bar of its own: this strip is where you grab it. */}
        <div className="pg-drag" data-tauri-drag-region />
        <main className="pg" ref={main}>
          {route.area === "today" ? <Today go={go} /> : Page ? <Page go={go} /> : <div className="soon"><h1>{cur?.label}</h1></div>}
        </main>
      </div>
      <SupportPrompt />
    </div>
  );
}
