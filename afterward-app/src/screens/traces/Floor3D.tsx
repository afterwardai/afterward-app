// The Swarm floor in 3D: an isometric diorama of the running agents, built with three.js and loaded only when shown.
// A project is a team pod of desks back to back with two low walls; idle agents sit on sofas in the lounge.
// The disc under a chair is the agent's state: blue working, amber waiting for you, grey when it does not say.
// Screens glow the same colour. Papers on a desk are uncommitted files; the green tray holds unpushed commits.
import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { CSS2DObject, CSS2DRenderer } from "three/addons/renderers/CSS2DRenderer.js";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";
import type { AgentState, LiveAgent } from "./types";
import { name } from "./who";

export type Theme = "office" | "station" | "plan";
export interface FloorProps {
  agents: LiveAgent[]; theme: Theme; pick: number | null; hover: number | null; names: boolean;
  /** Pointer over an agent, with where on screen, or null when it leaves. */
  onHover: (pid: number | null, at?: { x: number; y: number }) => void;
  onPick: (pid: number | null) => void;
  lounge: string;
}

const URGENT: Record<AgentState, number> = { needs_input: 0, working: 1, unknown: 2, idle: 3 };
const TEAM = ["#4f9a8a", "#c0697f", "#8571b5", "#7d9a4e", "#c4835a", "#9a679e", "#5f8f6a", "#6f8fa8"];
const SKIN = ["#f1cba8", "#e0b08a", "#b07a55", "#7f5338"];
const HAIR = ["#2f2622", "#5b3a26", "#b07c45", "#1b1b20", "#9a9a9a", "#7a2f22"];
const hash = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

interface Palette {
  bg: string; ground: string; slab: string; wall: string; trimTint: number; desk: string; leg: string; chair: string; screenOff: string; sofa: string; table: string;
  paper: string; work: string; wait: string; unknown: string; sky: string; groundLight: string; sun: number; hemi: number; lines: boolean; shadows: boolean; suit: string;
}
const PALETTE: Record<Theme, Palette> = {
  office: { bg: "#efebe4", ground: "#e8e2d7", slab: "#f7f4ee", wall: "#fbfaf6", trimTint: 0.9, desk: "#d2ac7f", leg: "#3d4049", chair: "#4a4f5c", screenOff: "#1b1d22",
    sofa: "#8e89c6", table: "#b98d61", paper: "#ffffff", work: "#4f5cf0", wait: "#f59e0b", unknown: "#9aa0a8", sky: "#fffaf2", groundLight: "#c9bfae", sun: 2.3, hemi: 1.25,
    lines: false, shadows: true, suit: "" },
  station: { bg: "#080b17", ground: "#0b0f1f", slab: "#161c3a", wall: "#1d2550", trimTint: 1, desk: "#2b3468", leg: "#151a36", chair: "#202852", screenOff: "#0a0d20",
    sofa: "#2f3a7a", table: "#2b3468", paper: "#8d97dd", work: "#5ee6d0", wait: "#ffb02e", unknown: "#6c74a8", sky: "#9fb0ff", groundLight: "#0d1022", sun: 1.5, hemi: 0.9,
    lines: false, shadows: true, suit: "#e9ecff" },
  plan: { bg: "#ffffff", ground: "#ffffff", slab: "#ffffff", wall: "#ffffff", trimTint: 0, desk: "#ffffff", leg: "#ffffff", chair: "#ffffff", screenOff: "#ffffff",
    sofa: "#ffffff", table: "#ffffff", paper: "#ffffff", work: "#4f46e5", wait: "#f59e0b", unknown: "#9aa0a8", sky: "#ffffff", groundLight: "#ffffff", sun: 0, hemi: 3,
    lines: true, shadows: false, suit: "" },
};

// MARK: layout, in metres more or less

const CW = 1.7, PAIR = 3.7, PAIR_GAP = 0.9, PAD = 0.95, GAP = 1.3;
interface Seat { a: LiveAgent; x: number; z: number; far: boolean }
interface Zone { key: string; lounge: boolean; x: number; z: number; w: number; d: number; hue: string; seats: Seat[]; waiting: number; cols: number }

function zone(key: string, list: LiveAgent[], lounge: boolean): Zone {
  const n = list.length, cols = Math.min(lounge ? 4 : 3, Math.ceil(n / 2)), per = cols * 2, pairs = Math.ceil(n / per);
  const seats = list.map((a, i) => {
    const p = Math.floor(i / per), j = i % per, far = j < cols;
    const zc = PAD + 0.5 + p * (PAIR + PAIR_GAP) + PAIR / 2;
    return { a, x: PAD + (j % cols) * CW + CW / 2, z: zc + (far ? -1 : 1) * 0.42, far };
  });
  const d = PAD + 0.5 + pairs * PAIR + (pairs - 1) * PAIR_GAP + PAD;
  return { key, lounge, x: 0, z: 0, w: Math.max(cols * CW + PAD * 2, 3.6), d, hue: lounge ? "#c9a06a" : TEAM[hash(key) % TEAM.length], seats, cols,
    waiting: list.filter((a) => a.state === "needs_input").length };
}

/** Pods in rows, the rows as wide as suits the canvas: `aspect` is its width over height. */
function plan(agents: LiveAgent[], aspect: number): Zone[] {
  const by = new Map<string, LiveAgent[]>();
  for (const a of agents.filter((a) => a.state !== "idle")) { const k = a.project || "No folder"; by.set(k, [...(by.get(k) ?? []), a]); }
  const zones = [...by].map(([k, list]) => zone(k, list.sort((a, b) => URGENT[a.state] - URGENT[b.state] || a.pid - b.pid), false))
    .sort((a, b) => b.waiting - a.waiting || b.seats.length - a.seats.length || a.key.localeCompare(b.key));
  // distinct colours while there are enough; the name picks where to start, so a team keeps its colour when others come and go
  const used = new Set<number>();
  for (const z of zones) { let i = hash(z.key) % TEAM.length; while (used.has(i) && used.size < TEAM.length) i = (i + 1) % TEAM.length; used.add(i); z.hue = TEAM[i]; }
  const idle = agents.filter((a) => a.state === "idle");
  if (idle.length) zones.push(zone("lounge", idle, true));
  const area = zones.reduce((s, z) => s + (z.w + GAP) * (z.d + GAP), 0);
  const row = Math.max(...zones.map((z) => z.w), Math.sqrt(area * aspect * 0.95));
  let x = 0, z = 0, depth = 0;
  for (const zn of zones) {
    if (x > 0 && x + zn.w > row) { x = 0; z += depth + GAP; depth = 0; }
    zn.x = x; zn.z = z; x += zn.w + GAP; depth = Math.max(depth, zn.d);
  }
  // centre on the origin
  const w = Math.max(...zones.map((q) => q.x + q.w)), d = Math.max(...zones.map((q) => q.z + q.d));
  for (const q of zones) { q.x -= w / 2; q.z -= d / 2; }
  return zones;
}

// MARK: shared parts per theme

class Kit {
  geo = new Map<string, THREE.BufferGeometry>();
  mat = new Map<string, THREE.Material>();
  edges = new Map<THREE.BufferGeometry, THREE.EdgesGeometry>();
  line: THREE.LineBasicMaterial;
  hit = new THREE.MeshBasicMaterial({ visible: false });
  /** Materials one seat owns (its state and selection discs), freed when the floor is rebuilt. */
  own: THREE.Material[] = [];
  constructor(public p: Palette) { this.line = new THREE.LineBasicMaterial({ color: "#5b54d6", transparent: true, opacity: 0.75 }); }
  basic(o: THREE.MeshBasicMaterialParameters) { const m = new THREE.MeshBasicMaterial(o); this.own.push(m); return m; }
  flush() { for (const m of this.own) m.dispose(); this.own = []; }
  g<T extends THREE.BufferGeometry>(key: string, make: () => T): T { let x = this.geo.get(key); if (!x) { x = make(); this.geo.set(key, x); } return x as T; }
  m(color: string, opts: { emissive?: string; glow?: number; rough?: number; metal?: number; basic?: boolean } = {}) {
    const key = `${color}|${opts.emissive ?? ""}|${opts.glow ?? 0}|${opts.rough ?? 0.78}|${opts.metal ?? 0}|${opts.basic ? 1 : 0}`;
    let x = this.mat.get(key);
    if (!x) {
      x = this.p.lines && !opts.emissive ? new THREE.MeshBasicMaterial({ color: "#ffffff" })
        : opts.basic ? new THREE.MeshBasicMaterial({ color, toneMapped: false })
          : new THREE.MeshStandardMaterial({ color, roughness: opts.rough ?? 0.78, metalness: opts.metal ?? 0, emissive: opts.emissive ?? "#000000", emissiveIntensity: opts.glow ?? 0 });
      this.mat.set(key, x);
    }
    return x;
  }
  /** A mesh with this kit's shadows and, on the plan, its outline. */
  mesh(geo: THREE.BufferGeometry, mat: THREE.Material, cast = true): THREE.Mesh {
    const m = new THREE.Mesh(geo, mat);
    m.castShadow = cast && this.p.shadows; m.receiveShadow = this.p.shadows;
    if (this.p.lines) {
      let e = this.edges.get(geo); if (!e) { e = new THREE.EdgesGeometry(geo, 28); this.edges.set(geo, e); }
      m.add(new THREE.LineSegments(e, this.line));
    }
    return m;
  }
  dispose() { this.flush(); for (const g of this.geo.values()) g.dispose(); for (const m of this.mat.values()) m.dispose(); for (const e of this.edges.values()) e.dispose(); this.line.dispose(); this.hit.dispose(); }
}

const box = (k: Kit, w: number, h: number, d: number, r = 0) => k.g(`box${w}|${h}|${d}|${r}`, () => (r ? new RoundedBoxGeometry(w, h, d, 3, r) : new THREE.BoxGeometry(w, h, d)));

// MARK: building

interface SeatParts { ring: THREE.Mesh; sel: THREE.Mesh; pin: THREE.Mesh | null; label: HTMLElement; body: THREE.Group; arm: THREE.Object3D | null; armR: THREE.Object3D | null; seed: number; state: AgentState; far: boolean; float: boolean }

function stateColor(p: Palette, s: AgentState) { return s === "working" ? p.work : s === "needs_input" ? p.wait : s === "unknown" ? p.unknown : "#000000"; }

function buildZone(k: Kit, z: Zone, theme: Theme, loungeName: string, parts: Map<number, SeatParts>, hits: THREE.Mesh[]): THREE.Group {
  const p = k.p, g = new THREE.Group();
  g.position.set(z.x, 0, z.z);
  const team = new THREE.Color(z.hue);
  // floor slab with a coloured rug, and two low walls at the back and left so the inside stays in view
  const slabCol = theme === "office" ? `#${new THREE.Color(p.slab).lerp(team, 0.07).getHexString()}` : p.slab;
  const slab = k.mesh(box(k, z.w, 0.14, z.d, 0.05), k.m(slabCol), false); slab.position.set(z.w / 2, 0.07, z.d / 2); g.add(slab);
  if (!z.lounge && theme !== "plan") {
    const rug = k.mesh(box(k, z.w - 0.9, 0.02, z.d - 1.4, 0.01), k.m(`#${new THREE.Color(p.slab).lerp(team, theme === "station" ? 0.25 : 0.2).getHexString()}`), false);
    rug.position.set(z.w / 2, 0.15, z.d / 2 + 0.2); g.add(rug);
  }
  const wallH = theme === "station" ? 0.7 : 0.95, t = 0.12;
  const back = k.mesh(box(k, z.w, wallH, t), k.m(p.wall)); back.position.set(z.w / 2, wallH / 2 + 0.14, t / 2); g.add(back);
  const left = k.mesh(box(k, t, wallH, z.d), k.m(p.wall)); left.position.set(t / 2, wallH / 2 + 0.14, z.d / 2); g.add(left);
  if (theme !== "plan") {
    const trimMat = theme === "station" ? k.m(z.hue, { emissive: z.hue, glow: 1.6 }) : k.m(z.hue);
    const tb = k.mesh(box(k, z.w, 0.05, t + 0.02), trimMat, false); tb.position.set(z.w / 2, wallH + 0.165, t / 2); g.add(tb);
    const tl = k.mesh(box(k, t + 0.02, 0.05, z.d), trimMat, false); tl.position.set(t / 2, wallH + 0.165, z.d / 2); g.add(tl);
  }
  if (theme === "office") g.add(plant(k, z.w - 0.55, 0.55));

  // zone label at the front-left corner
  const el = document.createElement("div");
  el.className = "swm3-zone";
  const dot = document.createElement("i"); dot.style.background = z.hue; el.append(dot);
  const b = document.createElement("b"); b.textContent = z.lounge ? loungeName : z.key; el.append(b);
  const n = document.createElement("span"); n.textContent = z.lounge ? `${z.seats.length} idle` : String(z.seats.length); el.append(n);
  if (z.waiting) { const w = document.createElement("em"); w.textContent = String(z.waiting); w.title = `${z.waiting} waiting for you`; el.append(w); }
  const lab = new CSS2DObject(el); lab.center.set(0, 0); lab.position.set(0.15, 0.16, z.d + 0.05); g.add(lab);

  if (z.lounge) loungeFurniture(k, z, g);
  for (const s of z.seats) g.add(buildSeat(k, s, z, theme, parts, hits));
  return g;
}

function plant(k: Kit, x: number, z: number) {
  const g = new THREE.Group(); g.position.set(x, 0.14, z);
  const pot = k.mesh(k.g("pot", () => new THREE.CylinderGeometry(0.2, 0.15, 0.32, 18)), k.m("#c08a66")); pot.position.y = 0.16; g.add(pot);
  const leaf = k.g("leaf", () => new THREE.IcosahedronGeometry(0.28, 1));
  for (const [dx, dy, dz, s] of [[0, 0.55, 0, 1], [0.12, 0.75, -0.06, 0.75], [-0.1, 0.72, 0.08, 0.7]] as const) {
    const m = k.mesh(leaf, k.m("#6f9d58", { rough: 0.9 })); m.position.set(dx, dy, dz); m.scale.setScalar(s); g.add(m);
  }
  return g;
}

function loungeFurniture(k: Kit, z: Zone, g: THREE.Group) {
  const pairs = new Set(z.seats.map((s) => Math.round((s.z + (s.far ? 0.42 : -0.42)) * 100) / 100));
  for (const zc of pairs) {
    const cols = z.cols;
    const tbl = k.mesh(box(k, cols * CW - 0.6, 0.08, 0.9, 0.04), k.m(k.p.table, { rough: 0.6 })); tbl.position.set(PAD + (cols * CW) / 2, 0.52, zc); g.add(tbl);
    for (const dx of [-1, 1]) {
      const leg = k.mesh(box(k, 0.08, 0.36, 0.7), k.m(k.p.leg)); leg.position.set(PAD + (cols * CW) / 2 + dx * ((cols * CW) / 2 - 0.5), 0.32, zc); g.add(leg);
    }
  }
  if (k.p.lines) return;
  const machine = k.mesh(box(k, 0.5, 0.9, 0.5, 0.06), k.m("#3b3f4a", { rough: 0.4, metal: 0.3 })); machine.position.set(z.w - 0.55, 0.6, 0.45); g.add(machine);
}

function buildSeat(k: Kit, s: Seat, z: Zone, theme: Theme, parts: Map<number, SeatParts>, hits: THREE.Mesh[]): THREE.Group {
  const p = k.p, a = s.a, x = a.activity, g = new THREE.Group();
  // local frame: the agent sits at -z and faces +z, toward its desk; the far row is turned around
  g.position.set(s.x, 0.14, s.z);
  if (!s.far) g.rotation.y = Math.PI;
  const lounge = z.lounge, station = theme === "station";
  const seed = a.pid;

  // state disc under the chair, and a selection disc around it
  const ring = new THREE.Mesh(k.g("ring", () => new THREE.RingGeometry(0.74, 0.86, 56)), k.basic({ color: stateColor(p, a.state), transparent: true, opacity: a.state === "idle" ? 0 : 0.95, toneMapped: false, depthWrite: false }));
  ring.rotation.x = -Math.PI / 2; ring.position.set(0, 0.045, lounge ? -1.05 : -0.95); g.add(ring);
  const sel = new THREE.Mesh(k.g("sel", () => new THREE.CircleGeometry(0.95, 48)), k.basic({ color: "#4f46e5", transparent: true, opacity: 0, depthWrite: false, toneMapped: false }));
  sel.rotation.x = -Math.PI / 2; sel.position.set(0, 0.04, lounge ? -0.8 : -0.5); g.add(sel);
  // a small marker over the head while it works or waits, so state reads from any angle
  let pin: THREE.Mesh | null = null;
  if (a.state !== "idle") {
    const c = stateColor(p, a.state);
    pin = new THREE.Mesh(k.g("pin", () => new THREE.OctahedronGeometry(0.11, 0)), k.basic({ color: c, toneMapped: false }));
    pin.position.set(0, lounge ? 1.95 : 1.78, lounge ? -1.05 : -0.92); pin.scale.set(1, 1.5, 1); g.add(pin);
  }

  if (lounge) {
    const sofa = new THREE.Group(); sofa.position.set(0, 0, -1.05);
    const seat = k.mesh(box(k, 1.45, 0.34, 0.8, 0.12), k.m(p.sofa, { rough: 0.95 })); seat.position.y = 0.3; sofa.add(seat);
    const backr = k.mesh(box(k, 1.45, 0.62, 0.24, 0.1), k.m(p.sofa, { rough: 0.95 })); backr.position.set(0, 0.55, -0.32); sofa.add(backr);
    g.add(sofa);
    if (!p.lines) { const mug = k.mesh(k.g("mug", () => new THREE.CylinderGeometry(0.06, 0.055, 0.12, 14)), k.m("#ffffff")); mug.position.set(0.35, 0.62, 0); g.add(mug); }
  } else {
    // desk
    const top = k.mesh(box(k, 1.5, 0.07, 0.8, 0.025), k.m(p.desk, { rough: 0.55 })); top.position.set(0, 0.76, 0); g.add(top);
    for (const dx of [-0.68, 0.68]) { const leg = k.mesh(box(k, 0.06, 0.72, 0.66), k.m(p.leg, { rough: 0.5, metal: 0.4 })); leg.position.set(dx, 0.37, 0); g.add(leg); }
    // monitor facing the agent
    const glow = stateColor(p, a.state);
    const on = a.state === "working" || a.state === "needs_input";
    const stand = k.mesh(box(k, 0.06, 0.26, 0.06), k.m(p.leg, { metal: 0.4, rough: 0.4 })); stand.position.set(0, 0.92, 0.18); g.add(stand);
    const frame = k.mesh(box(k, 0.78, 0.46, 0.05, 0.015), k.m(station ? "#2b3468" : "#25272d", { rough: 0.4 })); frame.position.set(0, 1.22, 0.2); g.add(frame);
    const screen = new THREE.Mesh(k.g("screen", () => new THREE.PlaneGeometry(0.7, 0.38)), on ? k.m(glow, { emissive: glow, glow: station ? 1.8 : 1.15, rough: 0.3 }) : k.m(p.screenOff, { rough: 0.3 }));
    screen.position.set(0, 1.22, 0.172); screen.rotation.y = Math.PI; g.add(screen);
    const kb = k.mesh(box(k, 0.46, 0.025, 0.15, 0.01), k.m(station ? "#39437e" : "#e9e9ec")); kb.position.set(0, 0.81, -0.12); g.add(kb);
    // uncommitted files and unpushed commits
    const dirty = Math.min(a.git?.dirty ?? 0, 6);
    for (let i = 0; i < dirty; i++) {
      const sheet = k.mesh(box(k, 0.26, 0.012, 0.34), k.m(p.paper, { rough: 0.95 }));
      sheet.position.set(0.5 + (i % 2) * 0.02, 0.8 + i * 0.018, -0.05); sheet.rotation.y = (i % 3 - 1) * 0.12; g.add(sheet);
    }
    if ((a.git?.ahead ?? 0) > 0) {
      const tray = k.mesh(box(k, 0.3, 0.07, 0.24, 0.02), k.m("#4f9a63", { rough: 0.6 })); tray.position.set(-0.52, 0.83, -0.05); g.add(tray);
    }
    // chair
    const chair = new THREE.Group(); chair.position.set(0, 0, -0.95);
    const cseat = k.mesh(box(k, 0.6, 0.1, 0.56, 0.04), k.m(p.chair)); cseat.position.y = 0.5; chair.add(cseat);
    const cback = k.mesh(box(k, 0.58, 0.62, 0.09, 0.04), k.m(p.chair)); cback.position.set(0, 0.86, -0.28); chair.add(cback);
    const post = k.mesh(k.g("post", () => new THREE.CylinderGeometry(0.04, 0.04, 0.42, 10)), k.m(p.leg, { metal: 0.5, rough: 0.4 })); post.position.y = 0.24; chair.add(post);
    const base = k.mesh(k.g("cbase", () => new THREE.CylinderGeometry(0.3, 0.3, 0.04, 20)), k.m(p.leg, { metal: 0.5, rough: 0.4 })); base.position.y = 0.03; chair.add(base);
    g.add(chair);
  }

  // the agent
  const body = person(k, seed, z.hue, station, a.state, lounge);
  body.position.set(0, lounge ? 0.08 : 0, lounge ? -1.05 : -0.92);
  g.add(body);
  const arm = body.getObjectByName("armL") ?? null, armR = body.getObjectByName("armR") ?? null;

  // helpers it sent out: small figures standing beside the desk
  for (let i = 0; i < Math.min(x?.helpers ?? 0, 3); i++) {
    const h = k.mesh(k.g("helper", () => new THREE.CapsuleGeometry(0.09, 0.18, 4, 10)), k.m(station ? "#c8cdf5" : "#8f97f2"));
    h.position.set(-0.95, 0.24, -0.5 + i * 0.28); g.add(h);
    const hh = k.mesh(k.g("helperHead", () => new THREE.SphereGeometry(0.085, 14, 10)), k.m(station ? "#ffffff" : "#c9cdfa")); hh.position.set(-0.95, 0.49, -0.5 + i * 0.28); g.add(hh);
  }

  // hit box for the pointer
  const hit = new THREE.Mesh(k.g("hit", () => new THREE.BoxGeometry(1.6, 1.9, 2.2)), k.hit);
  hit.position.set(0, 0.9, -0.4); hit.userData.pid = a.pid; g.add(hit); hits.push(hit);

  // name over the head
  const el = document.createElement("div");
  el.className = `swm3-name st-${a.state}`;
  if (a.state === "needs_input") { const q = document.createElement("i"); q.textContent = "?"; el.append(q); }
  const t = document.createElement("span"); const nm = name(a); t.textContent = nm.length > 26 ? nm.slice(0, 25).trimEnd() + "…" : nm; el.append(t);
  if (x?.errors) { const e = document.createElement("em"); e.textContent = String(x.errors); e.title = `${x.errors} failed steps`; el.append(e); }
  const lab = new CSS2DObject(el); lab.position.set(0, lounge ? 2.25 : 2.1, lounge ? -1.05 : -0.92); lab.center.set(0.5, 1); g.add(lab);

  parts.set(a.pid, { ring, sel, pin, label: el, body, arm, armR, seed, state: a.state, far: s.far, float: station && lounge });
  return g;
}

function person(k: Kit, seed: number, team: string, station: boolean, state: AgentState, lounge: boolean): THREE.Group {
  const p = k.p, g = new THREE.Group();
  const skin = SKIN[seed % SKIN.length], hair = HAIR[(seed >> 2) % HAIR.length];
  const shirt = station ? p.suit : team;
  const torso = k.mesh(k.g("torso", () => new THREE.CapsuleGeometry(0.22, 0.34, 6, 16)), k.m(shirt, { rough: 0.85 }));
  torso.position.y = 0.86; torso.scale.set(1, 1, 0.78); g.add(torso);
  const legs = k.mesh(box(k, 0.42, 0.16, 0.5, 0.07), k.m(station ? p.suit : "#3c4150")); legs.position.set(0, 0.6, 0.18); g.add(legs);
  const headY = 1.36;
  if (station) {
    const helmet = k.mesh(k.g("helmet", () => new THREE.SphereGeometry(0.24, 28, 20)), k.m("#f4f6ff", { rough: 0.35 })); helmet.position.y = headY; g.add(helmet);
    const visor = k.mesh(k.g("visor", () => new THREE.SphereGeometry(0.248, 28, 20, Math.PI * 0.18, Math.PI * 0.64, Math.PI * 0.3, Math.PI * 0.34)), k.m("#141a44", { rough: 0.15, metal: 0.6 }));
    visor.position.y = headY; g.add(visor);
    const stripe = k.mesh(box(k, 0.1, 0.1, 0.02), k.m(team, { emissive: team, glow: 1.4 })); stripe.position.set(0.14, 1.0, 0.18); g.add(stripe);
  } else {
    const head = k.mesh(k.g("head", () => new THREE.SphereGeometry(0.17, 24, 18)), k.m(skin, { rough: 0.7 })); head.position.y = headY; g.add(head);
    // hair over the top and back, leaving the face toward the desk
    const cap = k.mesh(k.g("hair", () => new THREE.SphereGeometry(0.182, 24, 18, 0, Math.PI * 2, 0, Math.PI * 0.55)), k.m(hair, { rough: 0.9 }));
    cap.position.y = headY + 0.01; cap.rotation.x = -0.45; g.add(cap);
  }
  // arms: on the keyboard while working, one raised while waiting, resting otherwise
  const armGeo = k.g("arm", () => new THREE.CapsuleGeometry(0.06, 0.32, 4, 10));
  for (const side of [-1, 1]) {
    const pivot = new THREE.Group(); pivot.position.set(side * 0.27, 1.06, 0); pivot.name = side < 0 ? "armL" : "armR";
    const arm = k.mesh(armGeo, k.m(shirt, { rough: 0.85 })); arm.position.y = -0.2; pivot.add(arm);
    const hand = k.mesh(k.g("hand", () => new THREE.SphereGeometry(0.06, 12, 10)), k.m(station ? "#f4f6ff" : skin)); hand.position.y = -0.4; pivot.add(hand);
    if (lounge) pivot.rotation.x = -0.5;
    else if (state === "needs_input" && side > 0) { pivot.rotation.x = Math.PI * 0.92; pivot.rotation.z = -0.25; }
    else if (state === "working" || state === "needs_input") pivot.rotation.x = -1.15;
    else pivot.rotation.x = -0.35;
    g.add(pivot);
  }
  return g;
}

// MARK: the component

export default function Floor3D({ agents, theme, pick, hover, names, onHover, onPick, lounge }: FloorProps) {
  const host = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(false);
  const [height, setHeight] = useState(520);
  const api = useRef<{ setAgents: (a: LiveAgent[]) => void; setMarks: (pick: number | null, hover: number | null, names: boolean) => void; fit: () => void } | null>(null);
  const cb = useRef({ onHover, onPick }); cb.current = { onHover, onPick };

  // One renderer per theme: the theme changes lights, materials and background together.
  useEffect(() => {
    const el = host.current; if (!el) return;
    let renderer: THREE.WebGLRenderer;
    try { renderer = new THREE.WebGLRenderer({ antialias: true, alpha: false, powerPreference: "low-power" }); }
    catch { setFailed(true); return; }
    const p = PALETTE[theme], kit = new Kit(p);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = theme === "plan" ? THREE.NoToneMapping : THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = theme === "station" ? 1.05 : 1.0;
    renderer.shadowMap.enabled = p.shadows; renderer.shadowMap.type = THREE.PCFShadowMap;
    renderer.domElement.className = "swm3-gl";
    el.append(renderer.domElement);
    const labels = new CSS2DRenderer(); labels.domElement.className = "swm3-labels"; el.append(labels.domElement);

    const scene = new THREE.Scene(); scene.background = new THREE.Color(p.bg);
    const hemi = new THREE.HemisphereLight(p.sky, p.groundLight, p.hemi); scene.add(hemi);
    const sun = new THREE.DirectionalLight("#ffffff", p.sun);
    sun.castShadow = p.shadows; sun.shadow.mapSize.set(2048, 2048); sun.shadow.bias = -0.0004; sun.shadow.normalBias = 0.02; sun.shadow.radius = 4;
    scene.add(sun, sun.target);
    if (theme === "station") { const rim = new THREE.DirectionalLight("#7f8cff", 0.6); rim.position.set(-10, 6, -8); scene.add(rim); }
    const ground = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.MeshStandardMaterial({ color: p.ground, roughness: 1 }));
    ground.rotation.x = -Math.PI / 2; ground.receiveShadow = p.shadows; scene.add(ground);
    if (theme !== "office") {
      const grid = new THREE.GridHelper(400, theme === "plan" ? 400 : 200, theme === "plan" ? "#e4e4f6" : "#1a2146", theme === "plan" ? "#eeeefa" : "#121833");
      grid.position.y = 0.002; scene.add(grid);
    }

    const camera = new THREE.OrthographicCamera(-10, 10, 10, -10, 0.1, 400);
    const dir = new THREE.Vector3(0.24, 1.25, 1).normalize();
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true; controls.dampingFactor = 0.12; controls.screenSpacePanning = true;
    controls.minPolarAngle = 0.35; controls.maxPolarAngle = 1.05; controls.minZoom = 0.5; controls.maxZoom = 3.5;
    const az = Math.atan2(dir.x, dir.z); controls.minAzimuthAngle = az - 0.7; controls.maxAzimuthAngle = az + 0.7;

    let world = new THREE.Group(); scene.add(world);
    let parts = new Map<number, SeatParts>(); let hits: THREE.Mesh[] = [];
    let bounds = new THREE.Box3();
    let marks = { pick: null as number | null, hover: null as number | null, names: true };
    let lastKey = "", lastFit = "";
    let dirty = true;

    const size = () => ({ w: el.clientWidth, h: el.clientHeight });
    const fit = () => {
      const { w, h } = size(); if (!w || !h || bounds.isEmpty()) return;
      const c = bounds.getCenter(new THREE.Vector3());
      camera.position.copy(c).addScaledVector(dir, 60); camera.up.set(0, 1, 0); camera.lookAt(c);
      controls.target.copy(c);
      camera.updateMatrixWorld();
      // the box's corners in camera space give the extent to frame
      const inv = camera.matrixWorldInverse, pts = [bounds.min, bounds.max];
      let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
      for (const a of pts) for (const b of pts) for (const d of pts) {
        const v = new THREE.Vector3(a.x, b.y, d.z).applyMatrix4(inv); x0 = Math.min(x0, v.x); x1 = Math.max(x1, v.x); y0 = Math.min(y0, v.y); y1 = Math.max(y1, v.y);
      }
      const aspect = w / h, cw = (x1 - x0) * 1.06, ch = (y1 - y0) * 1.12;
      // the canvas takes the floor's own shape, within limits; the resize that follows frames it again
      const want = Math.round(Math.min(760, Math.max(380, w * (ch / cw))));
      if (Math.abs(want - h) > 6) setHeight(want);
      const halfH = Math.max(ch / 2, cw / 2 / aspect);
      camera.left = -halfH * aspect; camera.right = halfH * aspect; camera.top = halfH; camera.bottom = -halfH;
      camera.position.add(new THREE.Vector3((x0 + x1) / 2, (y0 + y1) / 2, 0).applyMatrix4(new THREE.Matrix4().extractRotation(camera.matrixWorld)));
      controls.target.add(new THREE.Vector3((x0 + x1) / 2, (y0 + y1) / 2, 0).applyMatrix4(new THREE.Matrix4().extractRotation(camera.matrixWorld)));
      camera.zoom = 1; camera.updateProjectionMatrix(); controls.update();
      // light the floor from the upper left, its shadow box sized to the floor
      const r = bounds.getSize(new THREE.Vector3()).length() / 2 + 2;
      sun.position.copy(c).add(new THREE.Vector3(-0.55, 1, 0.35).normalize().multiplyScalar(r * 1.6)); sun.target.position.copy(c);
      const sc = sun.shadow.camera; sc.left = -r; sc.right = r; sc.top = r; sc.bottom = -r; sc.near = 0.5; sc.far = r * 4; sc.updateProjectionMatrix();
      dirty = true;
    };
    const resize = () => {
      const { w, h } = size(); if (!w || !h) return;
      renderer.setSize(w, h, false); labels.setSize(w, h);
      const aspect = w / h, halfH = camera.top || 10;
      camera.left = -halfH * aspect; camera.right = halfH * aspect; camera.updateProjectionMatrix();
      dirty = true;
    };

    const applyMarks = () => {
      for (const [pid, q] of parts) {
        const on = pid === marks.pick, hot = pid === marks.hover;
        const sm = q.sel.material as THREE.MeshBasicMaterial; sm.opacity = on ? 0.2 : hot ? 0.1 : 0; sm.color.set(on ? "#4f46e5" : theme === "station" ? "#ffffff" : "#1d1d1b");
        q.label.classList.toggle("on", on); q.label.classList.toggle("hot", hot);
        q.label.classList.toggle("hide", !marks.names && !on && !hot && q.state !== "needs_input");
        // a waiting agent keeps its "?" with names off, without the name, so neighbours' bubbles do not collide
        q.label.classList.toggle("quiet", !marks.names && !on && !hot && q.state === "needs_input");
      }
      dirty = true;
    };

    const setAgents = (list: LiveAgent[]) => {
      const key = theme + JSON.stringify(list.map((a) => [a.pid, a.state, a.project, a.title, a.git?.dirty, a.git?.ahead, a.activity?.errors, a.activity?.helpers]));
      if (key === lastKey) return;
      lastKey = key;
      // CSS2D labels only leave the page when their own object is removed, not their group: take them out by hand
      world.traverse((o) => { if (o instanceof CSS2DObject) o.element.remove(); });
      scene.remove(world);
      kit.flush();
      world = new THREE.Group(); parts = new Map(); hits = [];
      const zones = list.length ? plan(list, Math.max(1, el.clientWidth / Math.max(420, el.clientHeight))) : [];
      for (const z of zones) world.add(buildZone(kit, z, theme, lounge, parts, hits));
      scene.add(world);
      bounds = zones.length ? new THREE.Box3(new THREE.Vector3(Math.min(...zones.map((z) => z.x)), 0, Math.min(...zones.map((z) => z.z))),
        new THREE.Vector3(Math.max(...zones.map((z) => z.x + z.w)), 2.2, Math.max(...zones.map((z) => z.z + z.d)))) : new THREE.Box3();
      // a height for the canvas that suits the floor's shape
      const fitKey = zones.map((z) => `${z.key}${z.w}${z.d}`).join();
      if (fitKey !== lastFit) { lastFit = fitKey; fit(); }
      applyMarks();
    };

    // pointer: hover and click (a press that moves is a pan or turn, not a click)
    const ray = new THREE.Raycaster(), ndc = new THREE.Vector2();
    let down: { x: number; y: number } | null = null, hovered: number | null = null;
    const pidAt = (e: PointerEvent) => {
      const r = renderer.domElement.getBoundingClientRect();
      ndc.set(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
      ray.setFromCamera(ndc, camera);
      const hit = ray.intersectObjects(hits, false)[0];
      return hit ? (hit.object.userData.pid as number) : null;
    };
    const move = (e: PointerEvent) => {
      if (down) return;
      const pid = pidAt(e), r = el.getBoundingClientRect();
      renderer.domElement.style.cursor = pid !== null ? "pointer" : "grab";
      if (pid !== hovered) { hovered = pid; }
      cb.current.onHover(pid, pid !== null ? { x: e.clientX - r.left, y: e.clientY - r.top } : undefined);
    };
    const leave = () => { hovered = null; cb.current.onHover(null); };
    const press = (e: PointerEvent) => { down = { x: e.clientX, y: e.clientY }; };
    const release = (e: PointerEvent) => {
      if (down && Math.hypot(e.clientX - down.x, e.clientY - down.y) < 5) cb.current.onPick(pidAt(e));
      down = null;
    };
    const cv = renderer.domElement;
    cv.addEventListener("pointermove", move); cv.addEventListener("pointerleave", leave); cv.addEventListener("pointerdown", press); window.addEventListener("pointerup", release);
    controls.addEventListener("change", () => { dirty = true; });

    // draw: every frame while something moves and the floor is on screen; otherwise only when asked
    const start = performance.now();
    let raf = 0, shown = true;
    const motion = !still();
    const tick = () => {
      raf = requestAnimationFrame(tick);
      if (!shown || document.hidden) return;
      const t = (performance.now() - start) / 1000;
      const moving = controls.update();
      if (motion) {
        for (const q of parts.values()) {
          if (q.state === "working") {
            q.body.position.y = Math.sin(t * 5 + q.seed) * 0.012;
            if (q.arm) q.arm.rotation.x = -1.15 + Math.sin(t * 14 + q.seed) * 0.08;
            if (q.armR) q.armR.rotation.x = -1.15 + Math.sin(t * 14 + q.seed + 1.7) * 0.08;
            q.ring.rotation.z = t * 0.6;
          } else if (q.state === "needs_input") {
            const s = 1 + (Math.sin(t * 3.2 + q.seed) + 1) * 0.08; q.ring.scale.set(s, s, 1);
            if (q.armR) q.armR.rotation.z = -0.25 + Math.sin(t * 4 + q.seed) * 0.22;
          } else if (q.float) q.body.position.y = 0.06 + Math.sin(t * 1.2 + q.seed) * 0.05;
          if (q.pin) { q.pin.rotation.y = t * 1.6 + q.seed; q.pin.position.y = 1.78 + (q.state === "needs_input" ? 0.12 : 0) + Math.sin(t * 2.4 + q.seed) * 0.04; }
        }
        dirty = true;
      }
      if (!dirty && !moving) return;
      dirty = false;
      renderer.render(scene, camera); labels.render(scene, camera);
    };
    const io = new IntersectionObserver(([e]) => { shown = e.isIntersecting; dirty = true; });
    io.observe(el);
    const ro = new ResizeObserver(() => { resize(); fit(); });
    ro.observe(el);
    raf = requestAnimationFrame(tick);

    api.current = { setAgents, setMarks: (pick, hover, names) => { marks = { pick, hover, names }; applyMarks(); }, fit };
    return () => {
      api.current = null;
      cancelAnimationFrame(raf); io.disconnect(); ro.disconnect();
      cv.removeEventListener("pointermove", move); cv.removeEventListener("pointerleave", leave); cv.removeEventListener("pointerdown", press); window.removeEventListener("pointerup", release);
      controls.dispose();
      scene.remove(world);
      ground.geometry.dispose(); (ground.material as THREE.Material).dispose();
      kit.dispose(); renderer.dispose(); renderer.forceContextLoss();
      renderer.domElement.remove(); labels.domElement.remove();
    };
  }, [theme, lounge]);

  useEffect(() => { api.current?.setAgents(agents); }, [agents, theme, lounge]);
  useEffect(() => { api.current?.setMarks(pick, hover, names); }, [pick, hover, names, agents, theme]);

  if (failed) return <div className="swm-empty"><b>This Mac could not start 3D drawing</b><p className="dim">The list beside it has every agent.</p></div>;
  return (
    <div className={`swm3 swm3-${theme}`} ref={host} style={{ minHeight: height }}>
      <button className="swm3-fit" onClick={() => api.current?.fit()} title="Show the whole floor again">Fit</button>
    </div>
  );
}
