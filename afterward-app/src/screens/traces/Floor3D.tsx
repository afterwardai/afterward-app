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
  bg: string; ground: string | null; grid: [string, string] | null; base: string; lip: string; cap: string; baseboard: string; wallBase: string; wallMix: number;
  floor: "planks" | "tiles" | null; wallpaper: "damask" | "panels" | null; glass: "sky" | "stars" | null;
  desk: string; leg: string; chair: string; screenOff: string; sofa: string; table: string; paper: string;
  work: string; wait: string; unknown: string; sky: string; groundLight: string; sun: number; sunColor: string; hemi: number;
  /** The blueprint: flat fills and light outlines instead of lit surfaces. */
  lines: boolean; fill: string; solid: string; line: string; shadows: boolean; suit: string; glow: boolean;
}
const PALETTE: Record<Theme, Palette> = {
  office: { bg: "#1f2a3a", ground: null, grid: null, base: "#6d625a", lip: "#9a6741", cap: "#e8e0d2", baseboard: "#7a4a2c", wallBase: "#f2e3bd", wallMix: 0.22,
    floor: "planks", wallpaper: "damask", glass: "sky",
    desk: "#efe6d8", leg: "#c9bfb0", chair: "#46506a", screenOff: "#1b1d22", sofa: "#8e89c6", table: "#9c5f45", paper: "#ffffff",
    work: "#5b63f5", wait: "#f59e0b", unknown: "#9aa0a8", sky: "#fff3df", groundLight: "#4a5468", sun: 2.6, sunColor: "#fff0da", hemi: 1.35,
    lines: false, fill: "", solid: "", line: "", shadows: true, suit: "", glow: false },
  station: { bg: "#060914", ground: null, grid: null, base: "#151a33", lip: "#2b3364", cap: "#3d477d", baseboard: "#202857", wallBase: "#2a3266", wallMix: 0.18,
    floor: "tiles", wallpaper: "panels", glass: "stars",
    desk: "#2b3468", leg: "#151a36", chair: "#202852", screenOff: "#0a0d20", sofa: "#2f3a7a", table: "#2b3468", paper: "#8d97dd",
    work: "#5ee6d0", wait: "#ffb02e", unknown: "#6c74a8", sky: "#9fb0ff", groundLight: "#0d1022", sun: 1.7, sunColor: "#dfe4ff", hemi: 1.0,
    lines: false, fill: "", solid: "", line: "", shadows: true, suit: "#e9ecff", glow: true },
  plan: { bg: "#0f3463", ground: "#0f3463", grid: ["#2c5d97", "#1b467b"], base: "", lip: "", cap: "", baseboard: "", wallBase: "", wallMix: 0,
    floor: null, wallpaper: null, glass: null,
    desk: "", leg: "", chair: "", screenOff: "", sofa: "", table: "", paper: "",
    work: "#8f9bff", wait: "#ffb02e", unknown: "#9fb3cf", sky: "#ffffff", groundLight: "#ffffff", sun: 0, sunColor: "#ffffff", hemi: 3,
    lines: true, fill: "#174a86", solid: "#dbe7ff", line: "#e6f0ff", shadows: false, suit: "", glow: false },
};

// MARK: painted surfaces, drawn once on a canvas

function rand(seed: number) { return () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; }
function paint(w: number, h: number, draw: (c: CanvasRenderingContext2D) => void, srgb = true): THREE.CanvasTexture {
  const cv = document.createElement("canvas"); cv.width = w; cv.height = h; draw(cv.getContext("2d")!);
  const t = new THREE.CanvasTexture(cv); if (srgb) t.colorSpace = THREE.SRGBColorSpace; t.wrapS = t.wrapT = THREE.RepeatWrapping; t.anisotropy = 4; return t;
}
const PAINT: Record<string, () => THREE.CanvasTexture> = {
  planks: () => paint(512, 512, (c) => {
    const r = rand(11), row = 64;
    for (let y = 0; y < 512; y += row) {
      let x = -Math.floor(r() * 200);
      while (x < 512) {
        const len = 150 + Math.floor(r() * 190), l = 50 + r() * 10, s = 42 + r() * 14, hu = 25 + r() * 8;
        c.fillStyle = `hsl(${hu} ${s}% ${l}%)`; c.fillRect(x, y, len, row);
        c.strokeStyle = "rgba(90,50,20,0.10)"; c.lineWidth = 1;
        for (let i = 0; i < 4; i++) { const gy = y + 8 + r() * (row - 16); c.beginPath(); c.moveTo(x, gy); c.bezierCurveTo(x + len / 3, gy + r() * 6 - 3, x + (len * 2) / 3, gy + r() * 6 - 3, x + len, gy); c.stroke(); }
        c.fillStyle = "rgba(70,38,18,0.55)"; c.fillRect(x, y, 2, row);
        x += len;
      }
      c.fillStyle = "rgba(70,38,18,0.6)"; c.fillRect(0, y, 512, 3);
    }
  }),
  tiles: () => paint(256, 256, (c) => {
    c.fillStyle = "#262e5c"; c.fillRect(0, 0, 256, 256);
    for (const [x, y] of [[0, 0], [128, 0], [0, 128], [128, 128]]) {
      c.fillStyle = "#2c356a"; c.fillRect(x + 4, y + 4, 120, 120);
      c.strokeStyle = "rgba(140,160,255,0.12)"; c.lineWidth = 2; c.strokeRect(x + 14, y + 14, 100, 100);
      c.fillStyle = "#4a5596"; for (const [bx, by] of [[10, 10], [118, 10], [10, 118], [118, 118]]) { c.beginPath(); c.arc(x + bx, y + by, 2.5, 0, 7); c.fill(); }
    }
    c.fillStyle = "rgba(94,230,208,0.35)"; c.fillRect(0, 126, 256, 2);
  }),
  damask: () => paint(256, 256, (c) => {
    c.fillStyle = "#ffffff"; c.fillRect(0, 0, 256, 256);
    c.strokeStyle = "rgba(120,80,20,0.13)"; c.lineWidth = 2;
    for (let i = -256; i < 512; i += 64) { c.beginPath(); c.moveTo(i, 0); c.lineTo(i + 256, 256); c.stroke(); c.beginPath(); c.moveTo(i + 256, 0); c.lineTo(i, 256); c.stroke(); }
    c.fillStyle = "rgba(150,100,30,0.18)";
    for (let y = 0; y <= 256; y += 64) for (let x = 0; x <= 256; x += 64) { c.beginPath(); c.ellipse(x, y + 32, 7, 11, 0, 0, 7); c.fill(); c.beginPath(); c.ellipse(x + 32, y, 7, 11, 0, 0, 7); c.fill(); }
  }),
  panels: () => paint(256, 256, (c) => {
    c.fillStyle = "#ffffff"; c.fillRect(0, 0, 256, 256);
    c.fillStyle = "rgba(0,0,20,0.28)"; for (let x = 0; x < 256; x += 64) c.fillRect(x, 0, 3, 256);
    c.fillStyle = "rgba(0,0,20,0.12)"; c.fillRect(0, 126, 256, 3);
    c.strokeStyle = "rgba(0,0,30,0.18)"; c.lineWidth = 2; for (let x = 0; x < 256; x += 64) { c.strokeRect(x + 14, 30, 36, 60); c.strokeRect(x + 14, 160, 36, 70); }
  }),
  rug: () => paint(256, 256, (c) => {
    c.fillStyle = "#ffffff"; c.fillRect(0, 0, 256, 256);
    c.fillStyle = "rgba(0,0,0,0.28)"; c.fillRect(0, 0, 256, 16); c.fillRect(0, 240, 256, 16); c.fillRect(0, 0, 16, 256); c.fillRect(240, 0, 16, 256);
    c.strokeStyle = "rgba(255,255,255,0.9)"; c.lineWidth = 3; c.strokeRect(24, 24, 208, 208);
    c.strokeStyle = "rgba(0,0,0,0.16)"; c.lineWidth = 7;
    for (let y = 56; y < 220; y += 36) { c.beginPath(); for (let x = 32; x <= 224; x += 24) c.lineTo(x, y + ((x / 24) % 2 ? 10 : -10)); c.stroke(); }
  }),
  sky: () => paint(64, 128, (c) => { const g = c.createLinearGradient(0, 0, 0, 128); g.addColorStop(0, "#f4f9ff"); g.addColorStop(1, "#9cc8ee"); c.fillStyle = g; c.fillRect(0, 0, 64, 128); }),
  stars: () => paint(256, 256, (c) => {
    const g = c.createLinearGradient(0, 0, 0, 256); g.addColorStop(0, "#0b1030"); g.addColorStop(1, "#1b1450"); c.fillStyle = g; c.fillRect(0, 0, 256, 256);
    const r = rand(5); for (let i = 0; i < 90; i++) { c.fillStyle = `rgba(255,255,255,${0.35 + r() * 0.65})`; const s = r() < 0.1 ? 2.5 : 1.2; c.fillRect(r() * 256, r() * 256, s, s); }
  }),
};

// MARK: layout, in metres more or less

const CW = 1.7, PAIR = 3.7, PAIR_GAP = 0.9, PAD = 0.95, GAP = 2.1;
interface Seat { a: LiveAgent; x: number; z: number; far: boolean }
interface Zone { key: string; lounge: boolean; x: number; z: number; w: number; d: number; hue: string; seats: Seat[]; waiting: number; cols: number }

function zone(key: string, list: LiveAgent[], lounge: boolean): Zone {
  const n = list.length, cols = Math.min(lounge ? 4 : 3, Math.ceil(n / 2)), per = cols * 2;
  const seats = list.map((a, i) => {
    const p = Math.floor(i / per), j = i % per, far = j < cols;
    const zc = PAD + 0.5 + p * (PAIR + PAIR_GAP) + PAIR / 2;
    return { a, x: PAD + (j % cols) * CW + CW / 2, z: zc + (far ? -1 : 1) * 0.42, far };
  });
  // the room ends a little past what stands in it: a lone row of desks needs no room for a row facing it
  const reach = Math.max(...seats.map((s) => s.z + (s.far ? (lounge ? 0.3 : 0.55) : 1.3)));
  const d = Math.max(reach + PAD, 4.2);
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
  return arrange(zones, aspect);
}

// The view looks down the (1, 0.9, 1) diagonal: screen x runs along x − z, screen y along x + z, less height.
const SIN = 0.9 / Math.hypot(1, 0.9, 1), COS = Math.sqrt(1 - SIN * SIN), R2 = Math.SQRT1_2;
const sx = (x: number, z: number) => (x - z) * R2;
const sy = (x: number, y: number, z: number) => (x + z) * R2 * SIN - y * COS;

/** Rooms in rows across the screen, the row width picked so the whole floor best fills the canvas. */
function arrange(zones: Zone[], aspect: number): Zone[] {
  const place = (rowW: number) => {
    const out: { x: number; z: number }[] = [];
    const overlaps = (i: number, x: number, z: number) => zones.slice(0, out.length).some((q, j) => j < i &&
      x < out[j].x + q.w + GAP && out[j].x < x + zones[i].w + GAP && z < out[j].z + q.d + GAP && out[j].z < z + zones[i].d + GAP);
    let row: number[] = [], t = 0;
    const flush = () => {
      // slide the row down the screen until it clears every room before it
      const base = row.map((i) => ({ ...out[i] }));
      for (let s = t; ; s += 0.25) {
        if (row.every((i, k) => !overlaps(i, base[k].x + s, base[k].z + s))) { row.forEach((i, k) => { out[i] = { x: base[k].x + s, z: base[k].z + s }; }); t = s; break; }
      }
      row = [];
    };
    let cx = 0, cz = 0, left = 0;
    zones.forEach((zn, i) => {
      if (row.length) {
        // step straight across the screen; clearing the last room along one axis is enough
        const prev = zones[i - 1], step = Math.min(prev.w, zn.d) + GAP, nx = cx + step, nz = cz - step;
        if (sx(nx + zn.w, nz) - left > rowW) { flush(); cx = 0; cz = 0; }
        else { cx = nx; cz = nz; }
      }
      if (!row.length) { cx = 0; cz = 0; left = sx(0, zn.d); }
      out[i] = { x: cx, z: cz }; row.push(i);
    });
    if (row.length) flush();
    return out;
  };
  const extent = (pos: { x: number; z: number }[]) => {
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
    pos.forEach((q, i) => { const z = zones[i];
      for (const [x, zz] of [[q.x, q.z], [q.x + z.w, q.z], [q.x, q.z + z.d], [q.x + z.w, q.z + z.d]]) {
        x0 = Math.min(x0, sx(x, zz)); x1 = Math.max(x1, sx(x, zz)); y0 = Math.min(y0, sy(x, 2.4, zz)); y1 = Math.max(y1, sy(x, -0.5, zz));
      } });
    return { w: x1 - x0, h: y1 - y0 };
  };
  const widths = zones.map((z) => (z.w + z.d) * R2), widest = Math.max(...widths), all = widths.reduce((a, b) => a + b, 0) + GAP * zones.length;
  let best = place(all), bestFit = 0;
  for (let k = 0; k <= 14; k++) {
    const pos = place(widest + ((all - widest) * k) / 14), e = extent(pos), fitScale = Math.min(aspect / e.w, 1 / e.h);
    if (fitScale > bestFit * 1.001) { bestFit = fitScale; best = pos; }
  }
  best.forEach((q, i) => { zones[i].x = q.x; zones[i].z = q.z; });
  // centre on the origin
  const x0 = Math.min(...zones.map((q) => q.x)), x1 = Math.max(...zones.map((q) => q.x + q.w)), z0 = Math.min(...zones.map((q) => q.z)), z1 = Math.max(...zones.map((q) => q.z + q.d));
  for (const q of zones) { q.x -= (x0 + x1) / 2; q.z -= (z0 + z1) / 2; }
  return zones;
}

// MARK: shared parts per theme

class Kit {
  geo = new Map<string, THREE.BufferGeometry>();
  mat = new Map<string, THREE.Material>();
  tex = new Map<string, THREE.Texture>();
  edges = new Map<THREE.BufferGeometry, THREE.EdgesGeometry>();
  line: THREE.LineBasicMaterial;
  hit = new THREE.MeshBasicMaterial({ visible: false });
  /** Materials one seat owns (its state and selection discs), freed when the floor is rebuilt. */
  own: THREE.Material[] = [];
  constructor(public p: Palette) { this.line = new THREE.LineBasicMaterial({ color: p.line || "#5b54d6", transparent: true, opacity: 0.8 }); }
  basic(o: THREE.MeshBasicMaterialParameters) { const m = new THREE.MeshBasicMaterial(o); this.own.push(m); return m; }
  flush() { for (const m of this.own) m.dispose(); this.own = []; }
  g<T extends THREE.BufferGeometry>(key: string, make: () => T): T { let x = this.geo.get(key); if (!x) { x = make(); this.geo.set(key, x); } return x as T; }
  t(name: string): THREE.Texture { let x = this.tex.get(name); if (!x) { x = PAINT[name](); this.tex.set(name, x); } return x; }
  /** A material made once under a key, such as a painted surface. */
  own1<T extends THREE.Material>(key: string, make: () => T): T { let x = this.mat.get(key); if (!x) { x = make(); this.mat.set(key, x); } return x as T; }
  m(color: string, opts: { emissive?: string; glow?: number; rough?: number; metal?: number; basic?: boolean; solid?: boolean } = {}) {
    const key = `${color}|${opts.emissive ?? ""}|${opts.glow ?? 0}|${opts.rough ?? 0.78}|${opts.metal ?? 0}|${opts.basic ? 1 : 0}|${opts.solid ? 1 : 0}`;
    let x = this.mat.get(key);
    if (!x) {
      x = this.p.lines && !opts.emissive && !opts.basic ? new THREE.MeshBasicMaterial({ color: opts.solid ? this.p.solid : this.p.fill })
        : opts.basic ? new THREE.MeshBasicMaterial({ color, toneMapped: false })
          : new THREE.MeshStandardMaterial({ color, roughness: opts.rough ?? 0.78, metalness: opts.metal ?? 0, emissive: opts.emissive ?? "#000000", emissiveIntensity: opts.glow ?? 0 });
      if (opts.solid) x.userData.solid = true;
      this.mat.set(key, x);
    }
    return x;
  }
  /** A mesh with this kit's shadows and, on the plan, its outline (people stay solid, without one). */
  mesh(geo: THREE.BufferGeometry, mat: THREE.Material, cast = true): THREE.Mesh {
    const m = new THREE.Mesh(geo, mat);
    m.castShadow = cast && this.p.shadows; m.receiveShadow = this.p.shadows;
    if (this.p.lines && !mat.userData.solid) {
      let e = this.edges.get(geo); if (!e) { e = new THREE.EdgesGeometry(geo, 28); this.edges.set(geo, e); }
      m.add(new THREE.LineSegments(e, this.line));
    }
    return m;
  }
  dispose() {
    this.flush();
    for (const g of this.geo.values()) g.dispose(); for (const m of this.mat.values()) m.dispose(); for (const t of this.tex.values()) t.dispose(); for (const e of this.edges.values()) e.dispose();
    this.line.dispose(); this.hit.dispose();
  }
}

const box = (k: Kit, w: number, h: number, d: number, r = 0) => k.g(`box${w}|${h}|${d}|${r}`, () => (r ? new RoundedBoxGeometry(w, h, d, 3, r) : new THREE.BoxGeometry(w, h, d)));
/** A plane whose painted surface repeats every `su` by `sv` metres. */
const plane = (k: Kit, w: number, h: number, su = w, sv = h) => k.g(`pl${w}|${h}|${su}|${sv}`, () => {
  const g = new THREE.PlaneGeometry(w, h), uv = g.attributes.uv;
  for (let i = 0; i < uv.count; i++) uv.setXY(i, (uv.getX(i) * w) / su, (uv.getY(i) * h) / sv);
  return g;
});
const mix = (a: string, b: string, t: number) => `#${new THREE.Color(a).lerp(new THREE.Color(b), t).getHexString()}`;

// MARK: building

interface SeatParts { ring: THREE.Mesh; sel: THREE.Mesh; pin: THREE.Mesh | null; label: HTMLElement; body: THREE.Group; arm: THREE.Object3D | null; armR: THREE.Object3D | null; seed: number; state: AgentState; far: boolean; float: boolean }

function stateColor(p: Palette, s: AgentState) { return s === "working" ? p.work : s === "needs_input" ? p.wait : s === "unknown" ? p.unknown : "#000000"; }

const FLOOR = 0.14, WALL = 0.22, WALL_H = 2.0, BASE = 0.6;

function buildZone(k: Kit, z: Zone, theme: Theme, loungeName: string, parts: Map<number, SeatParts>, hits: THREE.Mesh[]): THREE.Group {
  const p = k.p, g = new THREE.Group();
  g.position.set(z.x, 0, z.z);
  if (p.lines) blueprintRoom(k, z, g); else diorama(k, z, g, theme);

  // room label at the front-left corner
  const el = document.createElement("div");
  el.className = "swm3-zone";
  const dot = document.createElement("i"); dot.style.background = z.hue; el.append(dot);
  const b = document.createElement("b"); b.textContent = z.lounge ? loungeName : z.key; el.append(b);
  const n = document.createElement("span"); n.textContent = String(z.seats.length); el.append(n);
  if (z.waiting) { const w = document.createElement("em"); w.textContent = String(z.waiting); w.title = `${z.waiting} waiting for you`; el.append(w); }
  const lab = new CSS2DObject(el); lab.center.set(0, 0); lab.position.set(0.1, p.lines ? FLOOR : FLOOR - BASE + 0.1, z.d + 0.05); g.add(lab);

  if (z.lounge) loungeFurniture(k, z, g);
  for (const s of z.seats) g.add(buildSeat(k, s, z, theme, parts, hits));
  return g;
}

/** The plan: a flat room with low outlined walls. */
function blueprintRoom(k: Kit, z: Zone, g: THREE.Group) {
  const slab = k.mesh(box(k, z.w, FLOOR, z.d), k.m("plan"), false); slab.position.set(z.w / 2, FLOOR / 2, z.d / 2); g.add(slab);
  const t = 0.12, h = 0.95;
  const back = k.mesh(box(k, z.w, h, t), k.m("plan")); back.position.set(z.w / 2, h / 2 + FLOOR, t / 2); g.add(back);
  const left = k.mesh(box(k, t, h, z.d), k.m("plan")); left.position.set(t / 2, h / 2 + FLOOR, z.d / 2); g.add(left);
  const tb = new THREE.Mesh(box(k, z.w, 0.04, t + 0.02), k.m(z.hue, { basic: true })); tb.position.set(z.w / 2, h + FLOOR + 0.02, t / 2); g.add(tb);
  const tl = new THREE.Mesh(box(k, t + 0.02, 0.04, z.d), k.m(z.hue, { basic: true })); tl.position.set(t / 2, h + FLOOR + 0.02, z.d / 2); g.add(tl);
}

/** A room cut out of the building: a thick floor block, two papered walls at the back, a window, pictures and a lamp. */
function diorama(k: Kit, z: Zone, g: THREE.Group, theme: Theme) {
  const p = k.p, station = theme === "station", w = z.w, d = z.d, t = WALL, top = FLOOR + WALL_H;
  const team = z.hue;
  // the block under the floor, with a lip in the floor's colour
  const base = k.mesh(box(k, w, BASE, d), k.m(p.base, { rough: 0.95 }), false); base.position.set(w / 2, FLOOR - BASE / 2 - 0.02, d / 2); g.add(base);
  const lip = k.mesh(box(k, w + 0.04, 0.1, d + 0.04), k.m(p.lip, { rough: 0.8 }), false); lip.position.set(w / 2, FLOOR - 0.05, d / 2); g.add(lip);
  const floorMat = k.own1(`floor|${p.floor}`, () => new THREE.MeshStandardMaterial({ map: k.t(p.floor!), roughness: station ? 0.55 : 0.72, metalness: station ? 0.3 : 0 }));
  const floor = k.mesh(plane(k, w - t, d - t, 2.4, 2.4), floorMat, false); floor.rotation.x = -Math.PI / 2; floor.position.set(t + (w - t) / 2, FLOOR + 0.002, t + (d - t) / 2); g.add(floor);
  // a rug under the desks in the team's colour
  const rugMat = k.own1(`rug|${team}`, () => new THREE.MeshStandardMaterial({ map: k.t("rug"), color: mix(team, "#ffffff", station ? 0.05 : 0.25), roughness: 1 }));
  const rug = k.mesh(plane(k, w - t - 1.0, d - t - 1.9, w - t - 1.0, d - t - 1.9), rugMat, false); rug.rotation.x = -Math.PI / 2; rug.position.set(t + (w - t) / 2, FLOOR + 0.006, t + 1.4 + (d - t - 1.9) / 2); g.add(rug);

  // walls: a plain block, the paper on its inside, a cap on top
  const wallCol = mix(p.wallBase, team, p.wallMix);
  const shell = k.m(p.cap, { rough: 0.9 });
  const back = k.mesh(box(k, w, WALL_H, t), shell); back.position.set(w / 2, FLOOR + WALL_H / 2, t / 2); g.add(back);
  const left = k.mesh(box(k, t, WALL_H, d), shell); left.position.set(t / 2, FLOOR + WALL_H / 2, d / 2); g.add(left);
  const paper = k.own1(`paper|${wallCol}`, () => new THREE.MeshStandardMaterial({ map: k.t(p.wallpaper!), color: wallCol, roughness: 0.95 }));
  const pb = k.mesh(plane(k, w - t, WALL_H, 1.3, 1.3), paper, false); pb.position.set(t + (w - t) / 2, FLOOR + WALL_H / 2, t + 0.003); g.add(pb);
  const pl = k.mesh(plane(k, d - t, WALL_H, 1.3, 1.3), paper, false); pl.rotation.y = Math.PI / 2; pl.position.set(t + 0.003, FLOOR + WALL_H / 2, t + (d - t) / 2); g.add(pl);
  const cap1 = k.mesh(box(k, w + 0.04, 0.08, t + 0.06, 0.03), k.m(p.cap, { rough: 0.85 })); cap1.position.set(w / 2, top + 0.04, t / 2); g.add(cap1);
  const cap2 = k.mesh(box(k, t + 0.06, 0.08, d + 0.04, 0.03), k.m(p.cap, { rough: 0.85 })); cap2.position.set(t / 2, top + 0.04, d / 2); g.add(cap2);
  // baseboards, and a rail in the team's colour
  const bb = k.m(p.baseboard, { rough: 0.7 });
  const b1 = k.mesh(box(k, w - t, 0.16, 0.04), bb, false); b1.position.set(t + (w - t) / 2, FLOOR + 0.08, t + 0.02); g.add(b1);
  const b2 = k.mesh(box(k, 0.04, 0.16, d - t), bb, false); b2.position.set(t + 0.02, FLOOR + 0.08, t + (d - t) / 2); g.add(b2);
  const railMat = station ? k.m(team, { emissive: team, glow: 1.8 }) : k.m(mix(team, "#000000", 0.15), { rough: 0.6 });
  const r1 = k.mesh(box(k, w - t, 0.06, 0.04), railMat, false); r1.position.set(t + (w - t) / 2, FLOOR + 0.92, t + 0.02); g.add(r1);
  const r2 = k.mesh(box(k, 0.04, 0.06, d - t), railMat, false); r2.position.set(t + 0.02, FLOOR + 0.92, t + (d - t) / 2); g.add(r2);

  // a window in the back wall
  const ww = Math.min(1.5, (w - t) * 0.36), wx = t + (w - t) * (z.lounge ? 0.5 : 0.4), wy = FLOOR + 1.35, wh = 0.95;
  const glass = k.own1(`glass|${p.glass}`, () => new THREE.MeshBasicMaterial({ map: k.t(p.glass!), toneMapped: false }));
  const pane = new THREE.Mesh(plane(k, ww, wh), glass); pane.position.set(wx, wy, t + 0.004); g.add(pane);
  const fm = k.m(station ? "#5a66a8" : "#f6f1e8", { rough: 0.6, metal: station ? 0.5 : 0 });
  for (const [dx, dy, bw, bh] of [[0, wh / 2, ww + 0.1, 0.06], [0, -wh / 2, ww + 0.16, 0.08], [-ww / 2, 0, 0.06, wh], [ww / 2, 0, 0.06, wh], [0, 0, 0.04, wh], [0, 0.08, ww, 0.04]] as const) {
    const bar = k.mesh(box(k, bw, bh, 0.06), fm, false); bar.position.set(wx + dx, wy + dy, t + 0.03); g.add(bar);
  }
  if (!station) {
    const cm = k.m("#f5eee0", { rough: 1 });
    for (const s of [-1, 1]) { const c = k.mesh(box(k, 0.24, wh + 0.4, 0.06, 0.02), cm); c.position.set(wx + s * (ww / 2 + 0.08), wy - 0.12, t + 0.1); g.add(c); }
    const rod = k.mesh(box(k, ww + 0.7, 0.03, 0.03), k.m("#c9b48a", { metal: 0.6, rough: 0.35 }), false); rod.position.set(wx, wy + wh / 2 + 0.2, t + 0.1); g.add(rod);
  }
  // a wall light beside it
  const sx = wx + ww / 2 + 0.75;
  if (sx < w - 0.9) {
    const sc = k.mesh(k.g("sconce", () => new THREE.CylinderGeometry(0.15, 0.08, 0.2, 16, 1, true)), k.m(station ? "#8f9bff" : "#f3ece0", { emissive: station ? "#8f9bff" : "#ffd9a0", glow: station ? 1.2 : 0.5, rough: 0.5 }));
    sc.position.set(sx, FLOOR + 1.55, t + 0.16); g.add(sc);
    const plate = k.mesh(box(k, 0.1, 0.22, 0.04), k.m("#5b4a3e", { rough: 0.6 }), false); plate.position.set(sx, FLOOR + 1.5, t + 0.03); g.add(plate);
  }
  // pictures on the left wall, or glowing panels on the station
  const pics = d > 5 ? [0.32, 0.62] : [0.45];
  pics.forEach((f, i) => {
    const pz = t + (d - t) * f, pc = TEAM[(hash(z.key) + i * 3 + 1) % TEAM.length];
    const frame = k.mesh(box(k, 0.05, 0.52, 0.7, 0.01), k.m(station ? "#39437e" : "#7a4a2a", { rough: 0.5 }), false); frame.position.set(t + 0.03, FLOOR + 1.45, pz); g.add(frame);
    const art = new THREE.Mesh(plane(k, 0.56, 0.38), station ? k.m(pc, { emissive: pc, glow: 1.1 }) : k.m(mix(pc, "#ffffff", 0.2), { rough: 0.9 }));
    art.rotation.y = Math.PI / 2; art.position.set(t + 0.058, FLOOR + 1.45, pz); g.add(art);
  });
  // a floor lamp in the back-left corner and a plant in the back-right
  if (!station) g.add(lamp(k, t + 0.42, t + 0.42));
  g.add(plant(k, w - 0.6, t + 0.42, station));
}

function lamp(k: Kit, x: number, z: number) {
  const g = new THREE.Group(); g.position.set(x, FLOOR, z);
  const metal = k.m("#9aa0a6", { metal: 0.7, rough: 0.35 });
  const foot = k.mesh(k.g("lampFoot", () => new THREE.CylinderGeometry(0.2, 0.22, 0.05, 20)), k.m("#7a3f2a", { rough: 0.5 })); foot.position.y = 0.03; g.add(foot);
  const pole = k.mesh(k.g("lampPole", () => new THREE.CylinderGeometry(0.03, 0.03, 1.6, 10)), metal); pole.position.y = 0.82; g.add(pole);
  const shade = k.mesh(k.g("lampShade", () => new THREE.CylinderGeometry(0.1, 0.24, 0.3, 20, 1, true)), k.m("#e8743b", { emissive: "#ffb070", glow: 0.35, rough: 0.6 }));
  shade.position.set(0.12, 1.62, 0.12); shade.rotation.z = -0.3; g.add(shade);
  return g;
}

function plant(k: Kit, x: number, z: number, station = false) {
  const g = new THREE.Group(); g.position.set(x, FLOOR, z);
  const pot = k.mesh(k.g("pot", () => new THREE.CylinderGeometry(0.22, 0.16, 0.36, 20)), k.m(station ? "#c8cdf5" : "#f4f1ec", { rough: 0.5 })); pot.position.y = 0.18; g.add(pot);
  const soil = k.mesh(k.g("soil", () => new THREE.CylinderGeometry(0.2, 0.2, 0.02, 20)), k.m("#4a3426"), false); soil.position.y = 0.35; g.add(soil);
  const leaf = k.g("blade", () => new THREE.ConeGeometry(0.07, 0.7, 6));
  const green = k.m(station ? "#4fd1a8" : "#5d9a46", { rough: 0.8, ...(station ? { emissive: "#1f6f5a", glow: 0.6 } : {}) });
  for (let i = 0; i < 9; i++) {
    const a = (i / 9) * Math.PI * 2, lean = 0.35 + (i % 3) * 0.15;
    const m = k.mesh(leaf, green); m.position.set(Math.cos(a) * 0.12, 0.62, Math.sin(a) * 0.12); m.rotation.set(Math.sin(a) * lean, 0, -Math.cos(a) * lean); g.add(m);
  }
  if (!station) {
    const bloom = k.g("bloom", () => new THREE.SphereGeometry(0.055, 10, 8)), yellow = k.m("#f4d03f", { rough: 0.6 });
    for (const [bx, by, bz] of [[0.18, 0.95, 0.05], [-0.12, 1.0, -0.1], [0.02, 1.05, 0.16]] as const) { const f = k.mesh(bloom, yellow); f.position.set(bx, by, bz); g.add(f); }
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
  const machine = k.mesh(box(k, 0.5, 0.9, 0.5, 0.06), k.m("#3b3f4a", { rough: 0.4, metal: 0.3 })); machine.position.set(z.w - 1.4, 0.6, 0.6); g.add(machine);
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
    const frame = k.mesh(box(k, 0.78, 0.46, 0.05, 0.015), k.m(station ? "#2b3468" : "#d6d8dd", { rough: 0.4 })); frame.position.set(0, 1.22, 0.2); g.add(frame);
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
    const h = k.mesh(k.g("helper", () => new THREE.CapsuleGeometry(0.09, 0.18, 4, 10)), k.m(station ? "#c8cdf5" : "#8f97f2", { solid: true }));
    h.position.set(-0.95, 0.24, -0.5 + i * 0.28); g.add(h);
    const hh = k.mesh(k.g("helperHead", () => new THREE.SphereGeometry(0.085, 14, 10)), k.m(station ? "#ffffff" : "#c9cdfa", { solid: true })); hh.position.set(-0.95, 0.49, -0.5 + i * 0.28); g.add(hh);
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
  const torso = k.mesh(k.g("torso", () => new THREE.CapsuleGeometry(0.22, 0.34, 6, 16)), k.m(shirt, { rough: 0.85, solid: true }));
  torso.position.y = 0.86; torso.scale.set(1, 1, 0.78); g.add(torso);
  const legs = k.mesh(box(k, 0.42, 0.16, 0.5, 0.07), k.m(station ? p.suit : "#3c4150", { solid: true })); legs.position.set(0, 0.6, 0.18); g.add(legs);
  const headY = 1.36;
  if (station) {
    const helmet = k.mesh(k.g("helmet", () => new THREE.SphereGeometry(0.24, 28, 20)), k.m("#f4f6ff", { rough: 0.35, solid: true })); helmet.position.y = headY; g.add(helmet);
    const visor = k.mesh(k.g("visor", () => new THREE.SphereGeometry(0.248, 28, 20, Math.PI * 0.18, Math.PI * 0.64, Math.PI * 0.3, Math.PI * 0.34)), k.m("#141a44", { rough: 0.15, metal: 0.6, solid: true }));
    visor.position.y = headY; g.add(visor);
    const stripe = k.mesh(box(k, 0.1, 0.1, 0.02), k.m(team, { emissive: team, glow: 1.4 })); stripe.position.set(0.14, 1.0, 0.18); g.add(stripe);
  } else {
    const head = k.mesh(k.g("head", () => new THREE.SphereGeometry(0.17, 24, 18)), k.m(skin, { rough: 0.7, solid: true })); head.position.y = headY; g.add(head);
    // hair over the top and back, leaving the face toward the desk
    const cap = k.mesh(k.g("hair", () => new THREE.SphereGeometry(0.182, 24, 18, 0, Math.PI * 2, 0, Math.PI * 0.55)), k.m(hair, { rough: 0.9, solid: true }));
    cap.position.y = headY + 0.01; cap.rotation.x = -0.45; g.add(cap);
  }
  // arms: on the keyboard while working, one raised while waiting, resting otherwise
  const armGeo = k.g("arm", () => new THREE.CapsuleGeometry(0.06, 0.32, 4, 10));
  for (const side of [-1, 1]) {
    const pivot = new THREE.Group(); pivot.position.set(side * 0.27, 1.06, 0); pivot.name = side < 0 ? "armL" : "armR";
    const arm = k.mesh(armGeo, k.m(shirt, { rough: 0.85, solid: true })); arm.position.y = -0.2; pivot.add(arm);
    const hand = k.mesh(k.g("hand", () => new THREE.SphereGeometry(0.06, 12, 10)), k.m(station ? "#f4f6ff" : skin, { solid: true })); hand.position.y = -0.4; pivot.add(hand);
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
    renderer.toneMappingExposure = theme === "station" ? 1.1 : 1.05;
    renderer.shadowMap.enabled = p.shadows; renderer.shadowMap.type = THREE.PCFShadowMap;
    renderer.domElement.className = "swm3-gl";
    el.append(renderer.domElement);
    const labels = new CSS2DRenderer(); labels.domElement.className = "swm3-labels"; el.append(labels.domElement);

    const scene = new THREE.Scene(); scene.background = new THREE.Color(p.bg);
    const hemi = new THREE.HemisphereLight(p.sky, p.groundLight, p.hemi); scene.add(hemi);
    const sun = new THREE.DirectionalLight(p.sunColor, p.sun);
    sun.castShadow = p.shadows; sun.shadow.mapSize.set(2048, 2048); sun.shadow.bias = -0.0004; sun.shadow.normalBias = 0.02; sun.shadow.radius = 4;
    scene.add(sun, sun.target);
    if (theme === "station") { const rim = new THREE.DirectionalLight("#7f8cff", 0.6); rim.position.set(-10, 6, -8); scene.add(rim); }
    // the rooms float on the background; the plan lies on a gridded sheet
    const ground = p.ground ? new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.MeshBasicMaterial({ color: p.ground })) : null;
    if (ground) { ground.rotation.x = -Math.PI / 2; scene.add(ground); }
    const grid = p.grid ? new THREE.GridHelper(400, 400, p.grid[0], p.grid[1]) : null;
    if (grid) { grid.position.y = 0.002; scene.add(grid); }
    // stars around the station
    let stars: THREE.Points | null = null;
    if (theme === "station") {
      const r = rand(3), pos: number[] = [];
      for (let i = 0; i < 700; i++) { const a = r() * Math.PI * 2, u = r() * 2 - 1, rad = 60 + r() * 40; pos.push(Math.cos(a) * Math.sqrt(1 - u * u) * rad, u * rad * 0.6 - 20, Math.sin(a) * Math.sqrt(1 - u * u) * rad); }
      const sg = new THREE.BufferGeometry(); sg.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
      stars = new THREE.Points(sg, new THREE.PointsMaterial({ color: "#c9d2ff", size: 1.6, sizeAttenuation: false, transparent: true, opacity: 0.8 }));
      scene.add(stars);
    }

    const camera = new THREE.OrthographicCamera(-10, 10, 10, -10, 0.1, 400);
    // a true isometric view, a little lower than 35°, from the front-right so the two walls stand at the back
    const dir = new THREE.Vector3(1, 0.9, 1).normalize();
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true; controls.dampingFactor = 0.12; controls.screenSpacePanning = true;
    controls.minPolarAngle = 0.45; controls.maxPolarAngle = 1.2; controls.minZoom = 0.5; controls.maxZoom = 3.5;
    const az = Math.atan2(dir.x, dir.z); controls.minAzimuthAngle = az - 0.6; controls.maxAzimuthAngle = az + 0.6;

    let world = new THREE.Group(); scene.add(world);
    let parts = new Map<number, SeatParts>(); let hits: THREE.Mesh[] = [];
    let bounds = new THREE.Box3(), corners: THREE.Vector3[] = [];
    let marks = { pick: null as number | null, hover: null as number | null, names: true };
    let lastKey = "", lastFit = "", lastList: LiveAgent[] = [], lastAspect = 0;
    let dirty = true;

    const size = () => ({ w: el.clientWidth, h: el.clientHeight });
    const fit = () => {
      const { w, h } = size(); if (!w || !h || bounds.isEmpty()) return;
      const c = bounds.getCenter(new THREE.Vector3());
      camera.position.copy(c).addScaledVector(dir, 60); camera.up.set(0, 1, 0); camera.lookAt(c);
      controls.target.copy(c);
      camera.updateMatrixWorld();
      // the box's corners in camera space give the extent to frame
      // each room's own corners, not the box around them all: rows run on the diagonal, so that box's corners stand far out in the empty
      const inv = camera.matrixWorldInverse;
      let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
      for (const q of corners) {
        const v = q.clone().applyMatrix4(inv); x0 = Math.min(x0, v.x); x1 = Math.max(x1, v.x); y0 = Math.min(y0, v.y); y1 = Math.max(y1, v.y);
      }
      const aspect = w / h, cw = (x1 - x0) * 1.06, ch = (y1 - y0) * 1.12;
      // the canvas takes the floor's own shape, within limits; the resize that follows frames it again
      const want = Math.round(Math.min(Math.max(760, window.innerHeight * 0.78), Math.max(380, w * (ch / cw))));
      if (Math.abs(want - h) > 6) setHeight(want);
      const halfH = Math.max(ch / 2, cw / 2 / aspect);
      camera.left = -halfH * aspect; camera.right = halfH * aspect; camera.top = halfH; camera.bottom = -halfH;
      camera.position.add(new THREE.Vector3((x0 + x1) / 2, (y0 + y1) / 2, 0).applyMatrix4(new THREE.Matrix4().extractRotation(camera.matrixWorld)));
      controls.target.add(new THREE.Vector3((x0 + x1) / 2, (y0 + y1) / 2, 0).applyMatrix4(new THREE.Matrix4().extractRotation(camera.matrixWorld)));
      camera.zoom = 1; camera.updateProjectionMatrix(); controls.update();
      // light the floor from the upper left, its shadow box sized to the floor
      const r = bounds.getSize(new THREE.Vector3()).length() / 2 + 2;
      sun.position.copy(c).add(new THREE.Vector3(0.35, 1, 0.7).normalize().multiplyScalar(r * 1.6)); sun.target.position.copy(c);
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
      lastKey = key; lastList = list;
      // CSS2D labels only leave the page when their own object is removed, not their group: take them out by hand
      world.traverse((o) => { if (o instanceof CSS2DObject) o.element.remove(); });
      scene.remove(world);
      kit.flush();
      world = new THREE.Group(); parts = new Map(); hits = [];
      // rows shaped for the canvas as it stands (the list beside it often sets its height)
      lastAspect = el.clientWidth / Math.max(380, el.clientHeight);
      const zones = list.length ? plan(list, Math.max(0.8, lastAspect)) : [];
      for (const z of zones) world.add(buildZone(kit, z, theme, lounge, parts, hits));
      scene.add(world);
      const low = theme === "plan" ? 0 : FLOOR - BASE, high = theme === "plan" ? 1.6 : FLOOR + WALL_H + 0.3;
      corners = zones.flatMap((z) => [low, high].flatMap((y) => [[0, 0], [z.w, 0], [0, z.d], [z.w, z.d]].map(([dx, dz]) => new THREE.Vector3(z.x + dx, y, z.z + dz))));
      bounds = zones.length ? new THREE.Box3(new THREE.Vector3(Math.min(...zones.map((z) => z.x)), low, Math.min(...zones.map((z) => z.z))),
        new THREE.Vector3(Math.max(...zones.map((z) => z.x + z.w)), high, Math.max(...zones.map((z) => z.z + z.d)))) : new THREE.Box3();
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
    const ro = new ResizeObserver(() => {
      resize();
      // a canvas of quite another shape gets its rooms arranged again
      const a = el.clientWidth / Math.max(380, el.clientHeight);
      if (lastList.length && Math.abs(a - lastAspect) / lastAspect > 0.2) { lastKey = ""; lastFit = ""; setAgents(lastList); } else fit();
    });
    ro.observe(el);
    raf = requestAnimationFrame(tick);

    api.current = { setAgents, setMarks: (pick, hover, names) => { marks = { pick, hover, names }; applyMarks(); }, fit };
    return () => {
      api.current = null;
      cancelAnimationFrame(raf); io.disconnect(); ro.disconnect();
      cv.removeEventListener("pointermove", move); cv.removeEventListener("pointerleave", leave); cv.removeEventListener("pointerdown", press); window.removeEventListener("pointerup", release);
      controls.dispose();
      scene.remove(world);
      if (ground) { ground.geometry.dispose(); (ground.material as THREE.Material).dispose(); }
      grid?.dispose();
      if (stars) { stars.geometry.dispose(); (stars.material as THREE.Material).dispose(); }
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
