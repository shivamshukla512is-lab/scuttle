// Scuttle's built-in mascot: an original pixel-art crab, generated from code.
// Each frame is a grid of characters; each character is a palette colour.
// Tweak the shapes here and every animation updates.

import type { MascotState } from "../types";

export const CRAB_W = 28;
export const CRAB_H = 20;

export const PALETTE: Record<string, string> = {
  o: "#3b1d1d", // outline
  s: "#e8644a", // shell
  d: "#c44a36", // shell shade
  h: "#ff9b7a", // highlight
  b: "#ffe3c4", // belly
  w: "#ffffff", // eye white
  k: "#1a1a1a", // pupil
};

type Eyes = "open" | "up" | "blink" | "closed" | "happy" | "dizzy";
type Claws = "down" | "mid" | "up" | "upOpen";
type Legs = "a" | "b";

export interface Pose {
  eyes: Eyes;
  claws: Claws;
  legs: Legs;
}

const EYES: Record<Eyes, string[]> = {
  open: ["www", "wkw", "www"],
  up: ["wkw", "www", "www"],
  blink: ["...", "www", "..."],
  closed: ["...", "...", "www"],
  happy: [".w.", "w.w", "..."],
  dizzy: ["w.w", ".w.", "w.w"],
};

const CLAW_CLOSED = [".ooo.", "ohsso", "ossso", "osso.", ".oo.."];
const CLAW_OPEN = [".ooo.", "ohsso", "oso..", "osso.", ".oo.."];

// Where the left claw goes for each claw pose: top-left of the claw, plus the arm cells.
const CLAW_POS: Record<Claws, { x: number; y: number; arm: [number, number][]; open: boolean }> = {
  down: { x: 0, y: 8, arm: [[5, 11], [6, 12]], open: false },
  mid: { x: 0, y: 6, arm: [[4, 10], [5, 11], [6, 12]], open: false },
  up: { x: 1, y: 0, arm: [[3, 5], [4, 6], [4, 7], [5, 8], [6, 9]], open: false },
  upOpen: { x: 1, y: 0, arm: [[3, 5], [4, 6], [4, 7], [5, 8], [6, 9]], open: true },
};

function blank(): string[][] {
  return Array.from({ length: CRAB_H }, () => Array(CRAB_W).fill("."));
}

function stamp(g: string[][], pattern: string[], x0: number, y0: number, mirror: boolean) {
  pattern.forEach((row, dy) => {
    [...row].forEach((c, dx) => {
      if (c === ".") return;
      const x = mirror ? CRAB_W - 1 - (x0 + dx) : x0 + dx;
      const y = y0 + dy;
      if (x >= 0 && x < CRAB_W && y >= 0 && y < CRAB_H) g[y][x] = c;
    });
  });
}

function set(g: string[][], x: number, y: number, c: string, mirror = false) {
  const xx = mirror ? CRAB_W - 1 - x : x;
  if (xx >= 0 && xx < CRAB_W && y >= 0 && y < CRAB_H) g[y][xx] = c;
}

export function drawCrab(p: Pose): string[] {
  const g = blank();
  const cx = (CRAB_W - 1) / 2;
  const cy = 12.2;
  const rx = 8.2;
  const ry = 4.9;
  const inside = (x: number, y: number) => ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1;

  // Legs (drawn first so the body overlaps their tops)
  for (const mirror of [false, true]) {
    for (const lx of [8, 10, 12]) {
      set(g, lx, 16, "o", mirror);
      if (p.legs === "a") {
        set(g, lx - 1, 17, "o", mirror);
        set(g, lx - 1, 18, "o", mirror);
        set(g, lx - 2, 19, "o", mirror);
      } else {
        set(g, lx, 17, "o", mirror);
        set(g, lx - 1, 18, "o", mirror);
        set(g, lx - 1, 19, "o", mirror);
      }
    }
  }

  // Body: filled ellipse with an outline, shading and a belly
  let bottom = 0;
  for (let y = 0; y < CRAB_H; y++) {
    for (let x = 0; x < CRAB_W; x++) {
      if (!inside(x, y)) continue;
      bottom = Math.max(bottom, y);
      const edge = !inside(x - 1, y) || !inside(x + 1, y) || !inside(x, y - 1) || !inside(x, y + 1);
      g[y][x] = edge ? "o" : "s";
    }
  }
  for (let x = 0; x < CRAB_W; x++) {
    for (const y of [bottom - 1, bottom - 2]) if (g[y][x] === "s") g[y][x] = "d";
  }
  for (let x = 10; x <= 17; x++) if (g[bottom - 2][x] === "d") g[bottom - 2][x] = "b";
  for (let x = 11; x <= 16; x++) if (g[bottom - 1][x] === "d") g[bottom - 1][x] = "b";
  // Highlight
  [[8, 10], [9, 10], [10, 9], [9, 11]].forEach(([x, y]) => g[y][x] === "s" && (g[y][x] = "h"));

  // Eye stalks + eyes
  for (const mirror of [false, true]) {
    set(g, 10, 6, "o", mirror);
    set(g, 10, 7, "o", mirror);
  }
  // Both eyes are stamped un-mirrored so the pupils point the same way
  stamp(g, EYES[p.eyes], 9, 3, false);
  stamp(g, EYES[p.eyes], CRAB_W - 1 - 11, 3, false);

  // Claws + arms
  const cp = CLAW_POS[p.claws];
  for (const mirror of [false, true]) {
    for (const [x, y] of cp.arm) set(g, x, y, "o", mirror);
    stamp(g, cp.open ? CLAW_OPEN : CLAW_CLOSED, cp.x, cp.y, mirror);
  }

  return g.map((r) => r.join(""));
}

export interface Animation {
  frames: string[][];
  fps: number;
}

const pose = (eyes: Eyes, claws: Claws, legs: Legs = "a"): Pose => ({ eyes, claws, legs });

const ANIMS: Record<MascotState, Pose[] & { fps?: number }> = {
  idle: [pose("open", "down"), pose("open", "down"), pose("open", "down"), pose("blink", "down")],
  thinking: [pose("up", "down"), pose("up", "mid"), pose("up", "down"), pose("blink", "down")],
  working: [pose("open", "down", "a"), pose("open", "mid", "b")],
  waiting: [pose("open", "up"), pose("open", "upOpen")],
  done: [pose("happy", "up"), pose("happy", "upOpen")],
  error: [pose("dizzy", "mid", "a"), pose("dizzy", "down", "b")],
  sleeping: [pose("closed", "down")],
};

const FPS: Record<MascotState, number> = {
  idle: 2,
  thinking: 2,
  working: 8,
  waiting: 4,
  done: 6,
  error: 3,
  sleeping: 1,
};

export function crabAnimation(state: MascotState): Animation {
  return { frames: ANIMS[state].map(drawCrab), fps: FPS[state] };
}
