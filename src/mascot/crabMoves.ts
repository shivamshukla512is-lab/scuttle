// What the built-in crab does over time: one function per mood, plus the small things
// it does on its own when nothing is happening. Each takes seconds and returns a pose.

import type { Gaze, MascotState, Walk } from "../types";
import { MATTRESS, REST, type Bed, type Claw, type Effect, type Pose } from "./crabSprite";

const claw = (x: number, y: number, open = false): Claw => ({ x, y, open });
const every = (t: number, seconds: number) => Math.floor(t / seconds);
/** 0 → 1 → 0, for something that goes up and comes back. */
const arc = (p: number) => Math.sin(Math.PI * Math.min(1, Math.max(0, p)));
/** Holds at 1 in the middle, with short ramps at both ends. */
const hold = (p: number, ramp = 0.2) => Math.min(1, p / ramp, (1 - p) / ramp);

/** 0 to 1 between two moments, easing in and out. */
const ramp = (t: number, from: number, to: number) => {
  const p = Math.min(1, Math.max(0, (t - from) / (to - from)));
  return p * p * (3 - 2 * p);
};
/** Like `ramp`, but arrives with a small overshoot, for things that flop or drop into place. */
const flop = (t: number, from: number, to: number) => {
  const p = Math.min(1, Math.max(0, (t - from) / (to - from))) - 1;
  return 1 + 2.7 * p * p * p + 1.7 * p * p;
};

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
      mouth: "smile",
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
      squat: Math.sin(p * Math.PI * 8) > 0 ? 0.5 : 0,
      effects: p > 0.25 && p < 0.85 ? [{ art: every(p, 0.15) % 2 ? "star" : "twinkle", x: 1, y: 7 }] : [],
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
    seconds: 2.6,
    pose: (p) => {
      const reach = hold(p, 0.3);
      // A little tremble at the top of a really good stretch.
      const shake = p > 0.4 && p < 0.7 ? Math.sin(p * 160) * 0.4 : 0;
      return {
        squat: p < 0.2 ? 1.5 : -0.5 * reach,
        left: claw(1 + shake, -9 * reach),
        right: claw(1 - shake, -9 * reach),
        eyes: p > 0.85 ? "happy" : "closed",
        mouth: p > 0.25 && p < 0.75 ? "oh" : "smile",
      };
    },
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
        effects: [
          { art: "note", x: 1 + (beat % 3), y: 8 - ((p * 24) % 8) },
          { art: "noteTwo", x: 20 - (beat % 3), y: 8 - ((p * 24 + 4) % 8) },
        ],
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
      eyes: p > 0.25 && p < 0.75 ? "happy" : "open",
      mouth: "grin",
    }),
  },
  // Nods off, sinking lower each time, then jolts awake.
  doze: {
    seconds: 4.6,
    pose: (p) => {
      const nod = p < 0.72 ? Math.abs(Math.sin(p * 9)) * (0.6 + p * 2) : 0;
      return {
        eyes: p < 0.2 ? "half" : p < 0.72 ? "closed" : p < 0.86 ? "wide" : "open",
        squat: nod,
        y: p > 0.72 && p < 0.8 ? -2 * arc((p - 0.72) / 0.08) : 0,
        mouth: p < 0.72 ? "flat" : p < 0.86 ? "oh" : "smile",
        effects: p > 0.35 && p < 0.7 ? [{ art: p > 0.5 ? "snoreBig" : "snoreSmall", x: 15, y: 17 + nod }] : [],
      };
    },
  },
};

// ── Moods ──────────────────────────────────────────────────────────────────────

/** Eyes shut for a moment every few seconds, at slightly uneven times. */
function blinking(t: number): boolean {
  const beat = t % 7.3;
  return beat < 0.12 || (beat > 3.1 && beat < 3.22) || (beat > 3.36 && beat < 3.46);
}

/** A slow, even breath: 0 empty, 1 full. */
const sigh = (t: number, seconds: number) => (1 - Math.cos((t / seconds) * Math.PI * 2)) / 2;

const MOODS: Record<MascotState, (t: number) => Partial<Pose>> = {
  idle: (t) => {
    const b = sigh(t, 3.2);
    return { squat: 1 - b, left: claw(0, -b), right: claw(0, -b), eyes: blinking(t) ? "closed" : "open" };
  },
  // Claw to chin, with a thought cloud that ends in a bright idea.
  thinking: (t) => {
    const p = t % 4.8;
    const idea = p > 3.4;
    const effects: Effect[] = [];
    if (t > 0.3) effects.push({ art: "puff", x: 17, y: 9 });
    if (t > 0.6) {
      effects.push({ art: "cloud", x: 13, y: 1 + 0.5 * Math.sin(t * 2) });
      if (idea) effects.push({ art: "bulb", x: 17, y: 2 + 0.5 * Math.sin(t * 2) });
      else {
        for (let i = 0; i < 3; i++) {
          if (p > 0.6 + i * 0.5) effects.push({ art: "key", x: 16 + i * 2, y: 4 - Math.max(0, Math.sin(t * 4 - i * 0.9)) });
        }
      }
    }
    return {
      look: { x: 1, y: -1 },
      eyes: blinking(t) ? "closed" : "open",
      mouth: idea ? "smile" : "flat",
      squat: idea ? 0 : 0.5 + 0.5 * sigh(t, 3),
      // Taps its chin twice, then holds.
      left: claw(3, -1 + (t % 2.4 < 0.8 ? Math.abs(Math.sin(t * 8)) : 0)),
      effects,
    };
  },
  // Typing away on a tiny laptop, with a peek at you now and then.
  working: (t) => {
    const beat = every(t, 0.14) % 4;
    const peek = t % 6 > 5;
    return {
      squat: beat % 2 ? 0.5 : 0,
      y: -2,
      left: claw(2, peek ? 2 : beat === 0 ? 1 : 3),
      right: claw(2, peek ? 2 : beat === 2 ? 1 : 3),
      look: { x: peek ? 0 : beat < 2 ? -1 : 1, y: 0 },
      eyes: blinking(t) ? "closed" : "open",
      mouth: "smile",
      prop: "laptop",
      effects: peek ? [] : [{ art: every(t, 1.4) % 2 ? "note" : "noteTwo", x: 21 + Math.sin(t * 5), y: 8 - ((t % 1.4) / 1.4) * 7 }],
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
      effects: [{ art: "say", x: 9, y: p < 1 ? 1 - hop : 1 }],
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
      y: -4 * up,
      squat: p < 0.1 || p > 0.7 ? 1 : 0,
      legs: up > 0.1 ? "dangle" : "stand",
      prop: "partyHat",
      left: claw(1, beat ? -7 : -3, true),
      right: claw(1, beat ? -3 : -7, true),
      eyes: "happy",
      mouth: "grin",
      effects,
    };
  },
  // Bumped its head: sits down, sways, eyes squeezed shut.
  error: (t) => {
    const sway = Math.sin(t * 2.4);
    return {
      x: sway * 0.8,
      squat: 2 + 0.4 * sigh(t, 1.4),
      legs: "tucked",
      eyes: "dizzy",
      mouth: "wobble",
      prop: "plaster",
      left: claw(1, 3 + 0.5 * sway),
      right: claw(1, 3 - 0.5 * sway),
      // Seeing stars.
      effects: [0, 1, 2].map((i) => {
        const a = t * 2.6 + (i * Math.PI * 2) / 3;
        return { art: Math.sin(a) > 0 ? ("star" as const) : ("twinkle" as const), x: 12 + 8 * Math.cos(a), y: 6 + 2 * Math.sin(a) };
      }),
    };
  },
  sleeping: (t) => (t < TUCKED_IN ? goingToBed(t) : napping(t - TUCKED_IN)),
};

/** Seconds from the first yawn to fast asleep. */
const TUCKED_IN = 4.2;

/** A big yawn, then pillow, blanket and nightcap, in that order. */
function goingToBed(t: number): Partial<Pose> {
  const yawn = t < 1.5 ? hold(t / 1.5, 0.35) : 0;
  return {
    eyes: t < 0.3 || (t > 1.5 && t < 2.3) ? "half" : "closed",
    mouth: yawn > 0.5 ? "oh" : "flat",
    left: claw(1, -7 * yawn),
    right: claw(1, -5 * yawn),
    squat: -0.5 * yawn + ramp(t, 1.9, 2.5),
    y: -MATTRESS * ramp(t, 1.5, 1.9),
    bed: {
      pillow: flop(t, 1.5, 2),
      blanket: flop(t, 2.4, 3.1),
      cap: ramp(t, 3.3, 3.7),
      breath: 0,
      foot: false,
    },
  };
}

function napping(t: number): Partial<Pose> {
  const BREATH = 4;
  const b = sigh(t, BREATH);
  const effects: Effect[] = [];
  // Zs drift up while it breathes out; now and then a snore bubble grows instead.
  const n = every(t, BREATH);
  const p = (t % BREATH) / BREATH;
  if (n % 4 === 3) {
    if (p > 0.1 && p < 0.35) effects.push({ art: "snoreSmall", x: 14, y: 14 });
    else if (p >= 0.35 && p < 0.8) effects.push({ art: "snoreBig", x: 14, y: 12 });
    else if (p >= 0.8 && p < 0.86) effects.push({ art: "pop", x: 15, y: 13 });
  } else {
    if (p > 0.25) effects.push({ art: "zSmall", x: 2 + Math.sin(p * 7), y: 8 - 7 * (p - 0.25) });
    if (p > 0.55) effects.push({ art: "zBig", x: 6 + Math.sin(p * 7), y: 5 - 10 * (p - 0.55) });
  }
  // Every so often a foot sneaks out, wiggles, and goes back in.
  const beat = t % 23;
  return {
    legs: "tucked",
    squat: 1 - b,
    y: -MATTRESS,
    eyes: "closed",
    mouth: n % 4 === 3 && p < 0.86 ? "oh" : "smile",
    bed: {
      ...IN_BED,
      breath: b,
      foot: (beat > 14 && beat < 16) || (beat > 16.2 && beat < 17),
    },
    effects,
  };
}

const IN_BED: Bed = { pillow: 1, blanket: 1, cap: 1, breath: 0, foot: false };
/** Seconds to throw the covers off. */
export const WAKING = 0.7;

function wakingUp(t: number): Pose {
  return {
    ...REST,
    squat: 1 - ramp(t, 0, 0.3),
    y: -MATTRESS * (1 - ramp(t, 0.3, 0.6)),
    eyes: t < 0.15 ? "half" : "wide",
    mouth: "oh",
    left: claw(0, -4 * arc(t / WAKING)),
    right: claw(0, -4 * arc(t / WAKING)),
    bed: { pillow: 1 - ramp(t, 0.25, 0.65), blanket: 1 - ramp(t, 0, 0.35), cap: 1 - ramp(t, 0.1, 0.5), breath: 0, foot: false },
  };
}

export interface Scene {
  state: MascotState;
  /** Seconds since this mood began. */
  t: number;
  walk: Walk;
  /** Seconds he's been moving this way. */
  moved: number;
  /** How far round he's tumbled, in radians. */
  turn: number;
  gaze: Gaze;
  /** The idle act being performed, if any, and how far through it is (0 to 1). */
  act: { name: string; p: number } | null;
  /** Seconds since the pointer arrived, or null when it isn't on the crab. */
  petted: number | null;
  /** Seconds since landing from a drop or a fall. */
  landed: number;
  /** Seconds since it was last asleep. */
  woke: number;
}

/** The pose for this instant. Being carried beats walking, which beats the mood. */
export function poseFor(s: Scene): Pose {
  const { state, t, walk, gaze } = s;
  if (walk.mode === "thrown") {
    return {
      ...REST,
      legs: "dangle",
      step: every(t, 0.08),
      // Curled up into a ball, a little higher so his corners clear the bottom of the box.
      y: -2 * ramp(s.moved, 0, 0.12),
      turn: s.turn,
      eyes: "wide",
      mouth: "grin",
      left: claw(4, 1),
      right: claw(4, 1),
    };
  }
  if (walk.mode === "hit") {
    const away = walk.facingLeft ? 1 : -1;
    const from = walk.facingLeft ? 5 : 20;
    const fly = Math.min(1, s.moved / 0.24);
    return {
      ...REST,
      splat: walk.facingLeft ? -1 : 1,
      // Squashes, springs back, and settles.
      squash: 0.4 * Math.exp(-14 * s.moved) * Math.cos(32 * s.moved),
      step: every(t, 0.07),
      eyes: "dizzy",
      mouth: "oh",
      // Knocked loose by the bump.
      effects: [
        { art: "star", x: from + away * (12 + 6 * fly) - 1, y: 4 - 4 * fly },
        { art: "twinkle", x: from + away * (15 + 5 * fly), y: 10 - 3 * fly },
        { art: "star", x: from + away * (14 + 5 * fly) - 1, y: 21 + 2 * fly },
      ],
    };
  }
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
  if (s.landed < (walk.mode === "skid" ? 0.12 : 0.4)) {
    // Lands with a squash and kicks up a little dust.
    const p = s.landed / 0.4;
    return {
      ...REST,
      turn: s.turn,
      squat: p < 0.45 ? 2 : 2 * (1 - ramp(p, 0.45, 1)),
      eyes: p < 0.6 ? "closed" : "open",
      left: claw(0, 2 * (1 - p)),
      right: claw(0, 2 * (1 - p)),
      effects: [
        { art: p < 0.5 ? "dustBig" : "dust", x: 3 - 3 * p, y: 24 - 2 * p },
        { art: p < 0.5 ? "dustBig" : "dust", x: 20 + 3 * p, y: 24 - 2 * p },
      ],
    };
  }
  if (walk.mode === "skid") {
    // Heels dug in, leaning back, dust flying up in front.
    const ahead = walk.facingLeft ? -1 : 1;
    const p = (t % 0.2) / 0.2;
    return {
      ...REST,
      turn: s.turn,
      x: -ahead,
      squat: 1.5,
      look: { x: ahead, y: 0 },
      mouth: "wobble",
      left: claw(0, -5, true),
      right: claw(0, -5, true),
      effects: [{ art: p < 0.5 ? "dustBig" : "dust", x: (walk.facingLeft ? 0 : 23) + ahead * p, y: 24 - 3 * p }],
    };
  }
  if (walk.mode === "dazed") return { ...REST, ...MOODS.error(s.moved), prop: null };
  if (s.woke < WAKING && walk.mode === "still" && state !== "sleeping") return wakingUp(s.woke);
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
      // Hums to itself on the way.
      effects: t % 4 < 1.6 ? [{ art: every(t, 4) % 2 ? "noteTwo" : "note", x: (walk.facingLeft ? 19 : 4) + Math.sin(t * 5), y: 8 - 5 * (t % 4) }] : [],
    };
  }

  const pose: Pose = { ...REST, ...MOODS[state](t) };
  // Petting a sleeping crab doesn't wake it. It just has a nicer dream.
  if (state === "sleeping" && s.petted != null && t > TUCKED_IN) {
    const p = (s.petted % 2.4) / 2.4;
    return { ...pose, eyes: "happy", mouth: "smile", effects: [{ art: "heart", x: 3 + Math.sin(p * 8), y: 7 - 7 * p }] };
  }
  if (state !== "idle") return pose;
  if (s.petted != null) {
    const sway = Math.sin(s.petted * 7);
    const heart = (delay: number, x: number, art: Effect["art"]): Effect[] => {
      const p = ((s.petted! + delay) % 1.8) / 1.8;
      return p < 0.8 && s.petted! > delay * 0.5 ? [{ art, x: x + Math.sin(p * 8), y: 9 - 10 * p }] : [];
    };
    return {
      ...pose,
      x: sway * 0.6,
      eyes: "happy",
      mouth: "smile",
      squat: 0.5 + 0.5 * sway,
      left: claw(3, 1),
      right: claw(3, 1),
      effects: [...heart(0, 10, "heartBig"), ...heart(0.9, 3, "heart"), ...heart(1.3, 20, "heart")],
    };
  }
  if (s.act) return { ...pose, ...ACTS[s.act.name].pose(s.act.p) };
  return { ...pose, look: gaze };
}

/** A tumble in progress. Keeps its angle when he bounces and turns the other way. */
export class Tumble {
  private turn = 0;
  private last = 0;

  step(walk: Walk, t: number): number {
    const dt = Math.min(0.1, t - this.last);
    this.last = t;
    if (walk.mode === "thrown") {
      this.turn += (walk.facingLeft ? -1 : 1) * SPIN * dt;
    } else if (walk.mode === "skid" || walk.mode === "still") {
      // Lands on his feet: the shortest way round, quickly.
      const rest = Math.atan2(Math.sin(this.turn), Math.cos(this.turn)) * Math.exp(-28 * dt);
      this.turn = Math.abs(rest) < 0.05 ? 0 : rest;
    } else {
      this.turn = 0;
    }
    return this.turn;
  }
}
/** Radians per second. */
const SPIN = 13;

/** Eases claws and body from one pose to the next, so changing moods never snaps. */
export class Smoother {
  private last: { t: number; pose: Pose } | null = null;

  ease(pose: Pose, t: number): Pose {
    const last = this.last;
    // Falling and long gaps should be sudden.
    if (last && t - last.t < 0.25 && last.pose.legs !== "dangle") {
      const k = 1 - Math.exp(-22 * (t - last.t));
      const mix = (from: number, to: number) => (Math.abs(to - from) < 0.05 ? to : from + (to - from) * k);
      const arm = (from: Claw, to: Claw): Claw => ({ x: mix(from.x, to.x), y: mix(from.y, to.y), open: to.open });
      pose = {
        ...pose,
        squat: mix(last.pose.squat, pose.squat),
        left: arm(last.pose.left, pose.left),
        right: arm(last.pose.right, pose.right),
      };
    }
    this.last = { t, pose };
    return pose;
  }
}
