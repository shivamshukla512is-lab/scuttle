// What the built-in crab does over time: one function per mood, plus the small things
// it does on its own when nothing is happening. Each takes seconds and returns a pose.

import type { Gaze, MascotState, Walk } from "../types";
import { REST, type Claw, type Effect, type Pose } from "./crabSprite";

const claw = (x: number, y: number, open = false): Claw => ({ x, y, open });
const every = (t: number, seconds: number) => Math.floor(t / seconds);
/** 0 → 1 → 0, for something that goes up and comes back. */
const arc = (p: number) => Math.sin(Math.PI * Math.min(1, Math.max(0, p)));
/** Holds at 1 in the middle, with short ramps at both ends. */
const hold = (p: number, ramp = 0.2) => Math.min(1, p / ramp, (1 - p) / ramp);

// ── Idle: small one-off acts, each `p` = 0 → 1 over its own length ─────────────

interface Act {
  seconds: number;
  pose: (p: number) => Partial<Pose>;
}

export const ACTS: Record<string, Act> = {
  lookAround: {
    seconds: 2.4,
    pose: (p) => ({ look: { x: p < 0.45 ? -1 : 1, y: p > 0.8 ? -1 : 0 }, eyes: p > 0.42 && p < 0.48 ? "closed" : "open" }),
  },
  snip: {
    seconds: 1.4,
    pose: (p) => ({
      left: claw(0, -3 * hold(p), every(p, 0.125) % 2 === 1),
      right: claw(0, -3 * hold(p), every(p, 0.125) % 2 === 0),
      look: { x: p < 0.5 ? -1 : 1, y: 0 },
    }),
  },
  wave: {
    seconds: 1.8,
    pose: (p) => ({
      right: claw(Math.sin(p * Math.PI * 8) * hold(p), -9 * hold(p), true),
      eyes: "happy",
      mouth: "grin",
    }),
  },
  bubble: {
    seconds: 3.2,
    pose: (p) => {
      const effects: Effect[] = [];
      if (p > 0.1 && p < 0.3) effects.push({ art: "bubbleSmall", x: 14, y: 17 });
      else if (p >= 0.3 && p < 0.9) {
        const q = (p - 0.3) / 0.6;
        effects.push({ art: "bubble", x: 14 + 5 * q + Math.sin(q * 9), y: 15 - 14 * q });
      } else if (p >= 0.9 && p < 0.96) effects.push({ art: "pop", x: 19, y: 1 });
      return { mouth: p < 0.3 ? "oh" : "smile", look: { x: 1, y: p > 0.35 ? -1 : 0 }, effects };
    },
  },
  stretch: {
    seconds: 2,
    pose: (p) => ({
      squat: p < 0.25 ? 1 : 0,
      left: claw(1, -9 * hold(p, 0.3)),
      right: claw(1, -9 * hold(p, 0.3)),
      eyes: "closed",
      mouth: p > 0.25 && p < 0.75 ? "oh" : "flat",
    }),
  },
  dance: {
    seconds: 3.2,
    pose: (p) => {
      const beat = every(p, 1 / 8);
      const side = beat % 2 ? 1 : -1;
      return {
        x: side * arc((p * 8) % 1),
        squat: (p * 8) % 1 < 0.35 ? 1 : 0,
        left: claw(0, side < 0 ? -6 : 0, side < 0),
        right: claw(0, side > 0 ? -6 : 0, side > 0),
        legs: "walk",
        step: beat,
        eyes: "happy",
        mouth: "grin",
      };
    },
  },
  hop: {
    seconds: 0.9,
    pose: (p) => ({
      squat: p < 0.2 || p > 0.8 ? 1 : 0,
      y: -5 * arc((p - 0.2) / 0.6),
      legs: p > 0.2 && p < 0.8 ? "dangle" : "stand",
      left: claw(0, -3 * arc(p)),
      right: claw(0, -3 * arc(p)),
    }),
  },
  doze: {
    seconds: 3,
    pose: (p) => ({
      eyes: p < 0.25 ? "half" : p < 0.72 ? "closed" : p < 0.86 ? "wide" : "open",
      squat: p > 0.3 && p < 0.72 ? 1 : 0,
      mouth: p < 0.72 ? "flat" : "oh",
    }),
  },
};

// ── Moods ──────────────────────────────────────────────────────────────────────

/** Eyes shut for a moment every few seconds, at slightly uneven times. */
function blinking(t: number): boolean {
  const beat = t % 7.3;
  return beat < 0.12 || (beat > 3.1 && beat < 3.22) || (beat > 3.36 && beat < 3.46);
}

const breath = (t: number, seconds: number) => (t % seconds < seconds / 2 ? 0 : 1);

const MOODS: Record<MascotState, (t: number) => Partial<Pose>> = {
  idle: (t) => {
    const b = breath(t, 2.6);
    return { left: claw(0, b * 0.5), right: claw(0, b * 0.5), eyes: blinking(t) ? "closed" : "open" };
  },
  // Claw to chin, watching the dots go by.
  thinking: (t) => ({
    look: { x: every(t, 2.4) % 2 ? 1 : -1, y: -1 },
    eyes: blinking(t) ? "closed" : "open",
    mouth: "flat",
    right: claw(3, -1 + breath(t, 0.8) * 0.5),
    effects: [0, 1, 2].filter((i) => t % 2 > 0.4 * (i + 1)).map((i) => ({ art: "dot" as const, x: 9 + i * 3, y: 5 })),
  }),
  // Busy claws, tapping in turn.
  working: (t) => {
    const beat = every(t, 0.16) % 4;
    return {
      left: claw(3, beat === 0 ? -2 : 1),
      right: claw(3, beat === 2 ? -2 : 1),
      look: { x: beat < 2 ? -1 : 1, y: 0 },
      eyes: blinking(t) ? "closed" : "open",
      mouth: "flat",
    };
  },
  // Hop, hop, then wave at you.
  waiting: (t) => {
    const p = t % 2.4;
    const hop = p < 1 ? arc((p % 0.5) / 0.4) : 0;
    const wag = p >= 1 ? Math.sin(p * 14) : 0;
    return {
      y: -4 * hop,
      squat: p < 1 && p % 0.5 > 0.42 ? 1 : 0,
      legs: hop > 0.15 ? "dangle" : "stand",
      left: claw(1 + wag, -8, true),
      right: claw(1 - wag, -8, true),
      mouth: "oh",
      effects: [{ art: "bang", x: 12, y: (p < 1 ? 5 - 4 * hop : 5) - 1 }],
    };
  },
  done: (t) => {
    const p = t % 0.8;
    const beat = every(t, 0.8) % 2;
    const up = arc((p - 0.1) / 0.6);
    const effects: Effect[] = Array.from({ length: 9 }, (_, i) => {
      const q = (t * 0.7 + i * 0.37) % 1;
      return {
        art: (["confettiY", "confettiG", "confettiP"] as const)[i % 3],
        x: ((i * 7 + 2) % 25) + Math.sin(q * 6 + i),
        y: q * 22 - 1,
      };
    });
    return {
      y: -5 * up,
      squat: p < 0.1 || p > 0.7 ? 1 : 0,
      legs: up > 0.1 ? "dangle" : "stand",
      left: claw(1, beat ? -9 : -4, true),
      right: claw(1, beat ? -4 : -9, true),
      eyes: "happy",
      mouth: "grin",
      effects,
    };
  },
  // Tipped over, legs going.
  error: (t) => ({
    flipped: true,
    legs: "dangle",
    step: every(t, 0.14),
    x: Math.sin(t * 5) * 0.8,
    eyes: "dizzy",
    mouth: "wobble",
    left: claw(0, -2 + breath(t, 0.5)),
    right: claw(0, -1 - breath(t, 0.5)),
  }),
  sleeping: (t) => {
    const p = (t % 3.6) / 3.6;
    const effects: Effect[] = [];
    if (p > 0.1 && p < 0.85) effects.push({ art: "zSmall", x: 17 + 2 * p, y: 11 - 9 * p });
    if (p > 0.4) effects.push({ art: "zBig", x: 20 + p, y: 10 - 10 * (p - 0.4) });
    return {
      legs: "tucked",
      squat: 3,
      y: 0,
      eyes: "closed",
      mouth: breath(t, 3.6) ? "flat" : "smile",
      left: claw(2, 4 - breath(t, 3.6) * 0.5),
      right: claw(2, 4 - breath(t, 3.6) * 0.5),
      effects,
    };
  },
};

export interface Scene {
  state: MascotState;
  /** Seconds since this mood began. */
  t: number;
  walk: Walk;
  gaze: Gaze;
  /** The idle act being performed, if any, and how far through it is (0 to 1). */
  act: { name: string; p: number } | null;
  /** Seconds since the pointer arrived, or null when it isn't on the crab. */
  petted: number | null;
  /** Seconds since landing from a drop or a fall. */
  landed: number;
}

/** The pose for this instant. Being carried beats walking, which beats the mood. */
export function poseFor(s: Scene): Pose {
  const { state, t, walk, gaze } = s;
  if (walk.mode === "carried" || walk.mode === "fall") {
    return {
      ...REST,
      legs: "dangle",
      step: every(t, 0.12),
      eyes: walk.mode === "fall" ? "closed" : "wide",
      mouth: "oh",
      left: claw(1, -8 + Math.sin(t * 18) * 0.7, true),
      right: claw(1, -8 - Math.sin(t * 18) * 0.7, true),
    };
  }
  if (s.landed < 0.18) return { ...REST, squat: 2, eyes: "closed", left: claw(0, 2), right: claw(0, 2) };
  if (walk.mode === "walk") {
    const step = every(t, 0.09);
    return {
      ...REST,
      legs: "walk",
      step: walk.facingLeft ? step : 3000 - (step % 3000),
      squat: step % 4 < 2 ? 0 : 0.5,
      look: { x: walk.facingLeft ? -1 : 1, y: 0 },
      eyes: blinking(t) ? "closed" : "open",
      left: claw(0, step % 4 < 2 ? -1 : 0),
      right: claw(0, step % 4 < 2 ? 0 : -1),
    };
  }

  const pose: Pose = { ...REST, ...MOODS[state](t) };
  if (state !== "idle") return pose;
  if (s.petted != null) {
    const p = (s.petted % 1.6) / 1.6;
    return {
      ...pose,
      eyes: "happy",
      mouth: "grin",
      squat: s.petted % 0.8 < 0.4 ? 1 : 0,
      effects: p < 0.8 ? [{ art: "heart", x: 12 + Math.sin(p * 8), y: 9 - 9 * p }] : [],
    };
  }
  if (s.act) return { ...pose, ...ACTS[s.act.name].pose(s.act.p) };
  return { ...pose, look: gaze };
}
