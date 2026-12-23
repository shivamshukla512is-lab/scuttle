// Scuttle's built-in mascot: an original pixel-art crab, drawn from small hand-placed parts.
// Each part is a grid of characters; each character is a palette colour.
// Tweak the shapes here and every animation in crabMoves.ts picks them up.

/** Size of the drawing, in art pixels. The crab stands on the bottom row. */
export const ART_W = 26;
export const ART_H = 26;

export const PALETTE: Record<string, string> = {
  o: "#4a1f24", // outline
  s: "#ee6b4d", // shell
  d: "#cf4d3e", // shell shade
  h: "#ffa37f", // highlight
  p: "#ff8fa0", // pink (tongue, hearts)
  r: "#dd4a55", // cheeks
  w: "#fff8ef", // eye white
  k: "#2a1518", // pupil
  y: "#ffd166", // yellow (alerts, confetti)
  g: "#7cc4b4", // sea glass (matches the card)
  c: "#d9eef5", // bubbles and Zs
  // Bedding
  e: "#39766d", // nightcap edge
  G: "#a5dccf", // nightcap stripes
  n: "#fff1dc", // pillow, quilt hem and patches
  q: "#6d4038", // quilt seams
  a: "#edb552", // quilt: mustard
  u: "#8a5678", // quilt: plum
  U: "#a87296", // quilt: plum dots
  t: "#c9a88b", // pillow edge
  m: "#e8d3b8", // pillow shade
};

export type Eyes = "open" | "wide" | "half" | "closed" | "happy" | "dizzy";
export type Mouth = "smile" | "flat" | "oh" | "grin" | "wobble";
export type Legs = "stand" | "walk" | "dangle" | "tucked";

/** Claw offset from its resting place (art px; up is negative) and whether it's open. */
export interface Claw {
  x: number;
  y: number;
  open: boolean;
}

/** How far a made bed lifts the crab, in art px. */
export const MATTRESS = 3;

/** Bedtime things. Each goes from 0 (put away) to 1 (in place). */
export interface Bed {
  pillow: number;
  blanket: number;
  cap: number;
  /** How far up the blanket is lifted by a breath, in art px. */
  breath: number;
  /** A foot has found its way out from under the blanket. */
  foot: boolean;
}

/** A little extra drawn around the crab. */
export interface Effect {
  art: keyof typeof EFFECTS;
  x: number;
  y: number;
}

export interface Pose {
  /** Whole-crab offset in art px. Fractions are fine: they round to screen pixels, so hops stay smooth. */
  x: number;
  y: number;
  /** How far the body sinks into its legs, in art px. */
  squat: number;
  eyes: Eyes;
  /** Where the pupils point: -1, 0 or 1 each way. */
  look: { x: number; y: number };
  mouth: Mouth;
  left: Claw;
  right: Claw;
  legs: Legs;
  /** Turned clockwise about his middle, in radians, for tumbling through the air. */
  turn: number;
  /** Flat against a side of the screen: the left (-1) or right (1). */
  splat: -1 | 0 | 1;
  /** How much further the bump squashes him, from 0. */
  squash: number;
  /** Step in the leg cycle. */
  step: number;
  bed: Bed | null;
  effects: Effect[];
  /** Something it's wearing or using, drawn with the crab so it moves along. */
  prop: "laptop" | "partyHat" | "plaster" | null;
}

export const REST: Pose = {
  x: 0,
  y: 0,
  squat: 0,
  eyes: "open",
  look: { x: 0, y: 0 },
  mouth: "smile",
  left: { x: 0, y: 0, open: false },
  right: { x: 0, y: 0, open: false },
  legs: "stand",
  turn: 0,
  splat: 0,
  squash: 0,
  step: 0,
  bed: null,
  prop: null,
  effects: [],
};

const BODY = [
  "....oooooooo....",
  "..oohhssssssoo..",
  ".ohhsssssssssso.",
  "ohhsssssssssssso",
  "osssssssssssssso",
  "ossssssssssssddo",
  ".osssssssssdddo.",
  "..ooddddddddoo..",
  "....oooooooo....",
];

/** The same shell with the wind knocked out of it. */
const BODY_FLAT = [
  "...oooooo...",
  "..ohhsssso..",
  ".ohssssssso.",
  "ohhsssssssso",
  "ohssssssssso",
  "osssssssssso",
  "osssssssssso",
  "ossssssssddo",
  ".ossssssddo.",
  "..odddddoo..",
  "...oooooo...",
];

const CLAW_SHUT = [".oooo.", "ohsoso", "ohsoso", "osssdo", ".osdo.", "..oo.."];
const CLAW_OPEN = [".oo...", "oho.oo", "ohsoso", "osssdo", ".osdo.", "..oo.."];

const EYE_FRAME = [".oooo.", "owwwwo", "owwwwo", "owwwwo", "owwwwo", ".oooo."];
const EYE_LID = [".oooo.", "osssso", "osssso", "osssso", "osssso", ".ssss."];

const MOUTHS: Record<Mouth, string[]> = {
  smile: ["o..o", ".oo."],
  flat: ["....", ".oo."],
  oh: [".oo.", ".oo."],
  grin: ["oooo", ".pp."],
  wobble: [".o.o", "o.o."],
};

const PILLOW = [
  "..tttttttttttttttttttt..",
  ".tnnnnnnnnnnnnnnnnnnnnt.",
  "tnnnnnnnnnnnnnnnnnnnnnnt",
  "tnnnnnnnnnnnnnnnnnnnnnnt",
  "tnnnnnnnnnnnnnnnnnnnnmmt",
  "tnnnnnnnnnnnnnnnnnnnnmmt",
  "tnnnnnnnnnnnnnnnnnnnmmmt",
  "tnnnnnnnnnnnnnnnnnnmmmmt",
  ".tmmmmmmmmmmmmmmmmmmmmt.",
];

/** A patchwork quilt. The bottom rows only show while a breath lifts it. */
const BLANKET = [
  "...qqqqqqqqqqqqqqqqqqqq...",
  ".qqnnnnnnnnnnnnnnnnnnnnqq.",
  "qnnmnnmnnmnnmnnmnnmnnmnnnq",
  "qaaaaaaggggggnnnnnnuuuuuuq",
  "qanaanaGGGGGGnpnpnnuUuuUuq",
  "qaaaaaaggggggnpppnnuuuuuuq",
  "qaanaanGGGGGGnnpnnnuuUuuUq",
  "qnnnnnnuuuuuuaaaaaaggggggq",
  "qnpnpnnuUuuUuanaanaGGGGGGq",
  "qnpppnnuuuuuuaaaaaaggggggq",
  "qnnpnnnuuUuuUaanaanGGGGGGq",
  "qggggggnnnnnnuuuuuuaaaaaaq",
];

/** Claw tips tucked over the top of the blanket. */
const TUCKED_CLAW = [".oo.o.", "ohsoso", "osssso", ".oooo."];

const NIGHTCAP = [
  "...eeee....",
  "..eggGGee..",
  ".eggGGgggee",
  ".egGGggeenn",
  "onnnnnnonnn",
  "onnnnnmo.n.",
  ".oooooo....",
];

/** Seen from behind, with a heart where the logo goes. */
const LAPTOP = [
  "eeeeeeeeeeee",
  "egggggggggge",
  "egggpggpggge",
  "egggppppggge",
  "eggggppgggge",
  "egggggggggge",
  "GGGGGGGGGGGG",
];
const PARTY_HAT = ["..p..", ".ppp.", "..y..", ".gyg.", ".yyy.", "gyygy", "nnnnn"];
const PLASTER = ["n..n", ".nn.", "n..n"];

export const EFFECTS = {
  cloud: [
    "...ccccc...",
    ".cccwwwccc.",
    "ccwwwwwwwcc",
    "cwwwwwwwwwc",
    "ccwwwwwwwcc",
    ".ccccccccc.",
  ],
  puff: ["cc"],
  say: [
    ".nnnnnn.",
    "nnnssnnn",
    "nnnssnnn",
    "nnnssnnn",
    "nnnnnnnn",
    "nnnssnnn",
    ".nnnnnn.",
    "...nn...",
  ],
  bulb: [".yy.", "yyyy", "yyyy", ".tt."],
  key: ["u"],
  note: [".gg", ".g.", "gg."],
  noteTwo: [".aaaa", ".a..a", "aa.aa"],
  tear: ["c", "c"],
  heartBig: [".p.p.", "ppppp", "ppppp", ".ppp.", "..p.."],
  bang: ["yy", "yy", "yy", "..", "yy"],
  zBig: ["cccc", "..c.", ".c..", "cccc"],
  zSmall: ["ccc", ".c.", "ccc"],
  bubble: [".cc.", "c..c", "c..c", ".cc."],
  bubbleSmall: ["cc", "cc"],
  pop: ["c.c", "...", "c.c"],
  heart: ["p.p", "ppp", ".p."],
  dot: ["cc", "cc"],
  confettiY: ["y"],
  confettiG: ["g"],
  confettiP: ["p"],
  sweat: ["c", "c"],
  star: [".y.", "yyy", ".y."],
  twinkle: ["y"],
  dustBig: [".n.", "nnn"],
  dust: ["nn"],
  snoreSmall: [".c.", "c.c", ".c."],
  snoreBig: [".ccc.", "cn..c", "c...c", "c...c", ".ccc."],
} as const;

type Plot = (x: number, y: number, colour: string) => void;

function stamp(plot: Plot, art: readonly string[], x0: number, y0: number, mirror = false) {
  art.forEach((row, dy) => {
    for (let dx = 0; dx < row.length; dx++) {
      const c = row[mirror ? row.length - 1 - dx : dx];
      if (c !== ".") plot(x0 + dx, y0 + dy, PALETTE[c]);
    }
  });
}

const BODY_X = 5;
const BODY_Y = 14;

function drawLegs(plot: Plot, pose: Pose) {
  // Three legs a side, fanning out from under the shell.
  [7, 9, 11].forEach((x, i) => {
    for (const side of [0, 1]) {
      const put = (lx: number, y: number, c: string) => plot(side ? ART_W - 1 - lx : lx, y, PALETTE[c]);
      if (pose.legs === "tucked") {
        put(x - 1, 25, "o");
        continue;
      }
      if (pose.legs === "dangle") {
        const kick = (pose.step + i + side) % 2;
        put(x, 22, "d");
        put(x, 23, "d");
        put(x - kick, 24, "o");
        continue;
      }
      // Walking: neighbours step in turn, so some feet are always down.
      const lifted = pose.legs === "walk" && (pose.step + i + side * 2) % 3 === 0;
      const reach = pose.legs === "walk" && (pose.step + i + side * 2) % 3 === 1 ? 1 : 0;
      put(x, 22, "d");
      put(x - 1, 23, "d");
      if (lifted) {
        put(x - 1, 24, "o");
      } else {
        put(x - 1 - reach, 24, "d");
        put(x - 1 - reach, 25, "o");
      }
    }
  });
}

function drawEye(plot: Plot, pose: Pose, x: number, y: number) {
  switch (pose.eyes) {
    case "closed":
      stamp(plot, EYE_LID, x, y);
      stamp(plot, ["o..o", ".oo."], x + 1, y + 2);
      return;
    case "happy":
      stamp(plot, EYE_LID, x, y);
      stamp(plot, [".oo.", "o..o"], x + 1, y + 2);
      return;
    case "dizzy":
      // > <
      stamp(plot, EYE_LID, x, y);
      stamp(plot, ["oo..", "..oo", "oo.."], x + 1, y + 1, x > ART_W / 2);
      return;
  }
  stamp(plot, EYE_FRAME, x, y);
  if (pose.eyes === "wide") {
    stamp(plot, ["kk"], x + 2, y + 2);
    return;
  }
  stamp(plot, ["kk", "kk"], x + 2 + pose.look.x, y + 2 + pose.look.y);
  if (pose.eyes === "half") stamp(plot, ["ssss", "oooo"], x + 1, y + 1);
}

function drawArm(plot: Plot, claw: Claw, top: number, left: boolean) {
  // A two-pixel-thick arm from the shell to wherever the claw is.
  const from = { x: 6, y: top + 4 };
  const to = { x: 3 + claw.x, y: BODY_Y + 5 + claw.y };
  const n = Math.max(1, Math.round(Math.max(Math.abs(from.x - to.x), Math.abs(from.y - to.y))));
  for (let i = 0; i <= n; i++) {
    const x = Math.round(from.x + ((to.x - from.x) * i) / n);
    const y = Math.round(from.y + ((to.y - from.y) * i) / n);
    plot(left ? x : ART_W - 1 - x, y, PALETTE.o);
    plot(left ? x : ART_W - 1 - x, y + 1, PALETTE.d);
  }
}

/** His middle, in art pixels: the point he tumbles about. */
const MIDDLE = { x: ART_W / 2, y: 18 };
/** Where the side of the screen is when he's splatted on the right one. The box hangs over it. */
const WALL = 21;
/** He's drawn here first when he has to be turned or squashed. */
const scratch = document.createElement("canvas");

/** Splatted on the right side of the screen. */
function drawSplat(plot: Plot, pose: Pose) {
  const x = WALL - 12;
  // Legs and the far claw are still catching up.
  [15, 18, 21].forEach((y, i) => {
    const kick = (pose.step + i) % 2;
    stamp(plot, ["oddd"], x - 3, y + kick);
  });
  stamp(plot, BODY_FLAT, x, 13);
  drawEye(plot, pose, x, 9);
  drawEye(plot, pose, x + 6, 9);
  stamp(plot, ["rr"], x + 1, 18);
  stamp(plot, ["rr"], x + 9, 18);
  stamp(plot, MOUTHS[pose.mouth], x + 4, 18);
  stamp(plot, CLAW_OPEN, WALL - 6, 3, true);
  stamp(plot, CLAW_OPEN, x - 6, 8);
}

/** Draw a pose. `cell` is how many real screen pixels one art pixel covers. */
export function drawCrab(ctx: CanvasRenderingContext2D, pose: Pose, cell: number) {
  const { width, height } = ctx.canvas;
  ctx.clearRect(0, 0, width, height);
  // Feet on the canvas's bottom edge, centred.
  const ox = Math.floor((width - ART_W * cell) / 2);
  const oy = height - ART_H * cell;
  const rect = (x: number, y: number, c: string) => {
    ctx.fillStyle = c;
    ctx.fillRect(ox + Math.round(x * cell), oy + Math.round(y * cell), cell, cell);
  };
  if (pose.splat || pose.turn) {
    scratch.width = width;
    scratch.height = height;
    const loose = scratch.getContext("2d")!;
    const plot: Plot = (x, y, c) => {
      loose.fillStyle = c;
      loose.fillRect(ox + Math.round(x * cell), oy + Math.round(y * cell), cell, cell);
    };
    ctx.save();
    ctx.imageSmoothingEnabled = false;
    if (pose.splat) {
      drawSplat(plot, pose);
      if (pose.splat < 0) {
        ctx.translate(width, 0);
        ctx.scale(-1, 1);
      }
      // Pinned to the wall by his cheek.
      const y = oy + MIDDLE.y * cell;
      ctx.translate(width * 0.75, y);
      ctx.scale(1 - pose.squash, 1 + pose.squash * 0.5);
      ctx.translate(-(ox + WALL * cell), -y);
    } else {
      drawCrab(loose, { ...pose, turn: 0, y: 0, effects: [] }, cell);
      const [x, y] = [ox + MIDDLE.x * cell, oy + MIDDLE.y * cell];
      ctx.translate(x, y + Math.round(pose.y * cell));
      ctx.rotate(pose.turn);
      ctx.translate(-x, -y);
    }
    ctx.drawImage(scratch, 0, 0);
    ctx.restore();
    for (const e of pose.effects) stamp(rect, EFFECTS[e.art], e.x, e.y);
    return;
  }
  const crab: Plot = (x, y, c) => rect(x + pose.x, y + pose.y, c);

  const bed = pose.bed;
  // Bedding slides up from behind the taskbar's edge, and back down again.
  if (bed && bed.pillow > 0) stamp(rect, PILLOW, 1, 12 + 14 * (1 - bed.pillow));

  const top = BODY_Y + pose.squat;
  drawLegs(crab, pose);
  // Once the blanket is up, the arms are under it and only the claw tips show.
  const tucked = !!bed && bed.blanket > 0.6;
  if (!tucked) {
    drawArm(crab, pose.left, top, true);
    drawArm(crab, pose.right, top, false);
  }
  stamp(crab, BODY, BODY_X, top);
  drawEye(crab, pose, 6, top - 4);
  drawEye(crab, pose, 14, top - 4);
  stamp(crab, ["rr"], 7, top + 4);
  stamp(crab, ["rr"], 17, top + 4);
  stamp(crab, MOUTHS[pose.mouth], 11, top + 4);
  if (!tucked) {
    stamp(crab, pose.left.open ? CLAW_OPEN : CLAW_SHUT, pose.left.x, BODY_Y + 1 + pose.left.y);
    stamp(crab, pose.right.open ? CLAW_OPEN : CLAW_SHUT, ART_W - 6 - pose.right.x, BODY_Y + 1 + pose.right.y, true);
  }

  if (pose.prop === "partyHat") stamp(crab, PARTY_HAT, 15, top - 10);
  if (pose.prop === "plaster") stamp(crab, PLASTER, 11, top);
  if (pose.prop === "laptop") stamp(rect, LAPTOP, 7, 19);

  if (bed) {
    // The nightcap drops onto one eye, a little crooked.
    if (bed.cap > 0) stamp(crab, NIGHTCAP, 13, top - 9 - 20 * (1 - bed.cap));
    if (bed.blanket > 0) {
      const y = 18.5 + 8 * (1 - bed.blanket) - bed.breath;
      stamp(rect, BLANKET, 0, y);
      if (tucked) {
        stamp(rect, TUCKED_CLAW, 4, y - 1);
        stamp(rect, TUCKED_CLAW, 16, y - 1, true);
      }
      if (bed.foot) stamp(rect, ["dd.", ".dd", "..o"], 23, 21);
    }
  }
  for (const e of pose.effects) stamp(rect, EFFECTS[e.art], e.x, e.y);
}
