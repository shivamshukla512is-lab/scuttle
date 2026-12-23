export const MASCOT_STATES = [
  "idle",
  "thinking",
  "working",
  "waiting",
  "done",
  "error",
  "sleeping",
] as const;

export type MascotState = (typeof MASCOT_STATES)[number];

/** Window layout computed by the Rust side (logical pixels, relative to the window). */
export interface Layout {
  expanded: boolean;
  growUp: boolean;
  growLeft: boolean;
  crabX: number;
  crabY: number;
  /** Side of the square the crab is drawn in. */
  crabSize: number;
  /** Room for the card before it would leave the screen. */
  cardMaxH: number;
}

/** From config.rs, plus a few things Rust looks up. */
export interface Settings {
  autoPeek: boolean;
  activeMascot: string;
  debug: boolean;
  approvals: boolean;
  followApp: boolean;
  crabSize: "small" | "medium" | "large";
  wander: boolean;
  throwing: boolean;
  theme: "auto" | "light" | "dark";
  sound: "off" | "waiting" | "done";
  limitWarnings: boolean;
  hideInFullscreen: boolean;
  claudeConnected: boolean;
  startWithWindows: boolean;
  /** Every character installed, the built-in crab first. */
  mascots: { id: string; name: string }[];
  version: string;
}

/** The five states a mascot pack can provide. */
export type PackState = "idle" | "walk" | "waiting" | "done" | "error";

export interface StateAsset {
  /** Absolute path on disk; turned into a URL with convertFileSrc(). */
  path: string;
  /** Set for horizontal sprite sheets. */
  frames: number | null;
  fps: number | null;
}

export interface MascotPack {
  id: string;
  name: string;
  builtin: boolean;
  autoFlip: boolean;
  facing: "left" | "right";
  pixelated: boolean;
  states: Partial<Record<PackState, StateAsset>>;
}

/** How the crab is moving across the screen (from Rust's motion.rs). */
export interface Walk {
  mode: "still" | "walk" | "carried" | "fall" | "thrown" | "hit" | "skid" | "dazed";
  /** For "hit", which side of the screen he hit. */
  facingLeft: boolean;
}

/** Which way the mouse is from the crab: -1, 0 or 1 each way. Zero when it's far away. */
export interface Gaze {
  x: number;
  y: number;
}

export interface PendingApproval {
  id: string;
  tool: string;
  /** The whole request, never shortened. */
  detail: string;
  /** Set while Scuttle is holding the request so you can Allow/Deny from the card. */
  approvalId?: string | null;
  /** When Scuttle hands the question back to Claude Code (ms since epoch). */
  expiresMs?: number | null;
}

/** One Claude Code session (from Rust's live.rs). Numbers can be null until Claude Code reports them. */
export interface LiveSession {
  id: string;
  project: string;
  state: MascotState;
  model: string | null;
  effort: string | null;
  contextUsed: number | null;
  contextMax: number | null;
  /** Claude Code's own percentage (terminal only). */
  contextPct?: number | null;
  written: number;
  costUsd: number | null;
  /** What Claude is waiting on you for, oldest first. */
  pending: PendingApproval[];
  /** What Claude is doing right now, in plain words. */
  activity: string | null;
  /** The first line of Claude's last reply. */
  said: string | null;
  /** Tasks lined up for when Claude finishes, in order. */
  queued: string[];
  /** False = no hooks yet, the state is a guess from the transcript. */
  hooked: boolean;
  /** The Claude desktop app, not a Claude Code session: a state, but no numbers. */
  app: boolean;
  updatedMs: number;
}

export interface Usage {
  fiveHourUsed: number | null;
  fiveHourResets: number | null;
  sevenDayUsed: number | null;
  sevenDayResets: number | null;
  /** When Claude Code reported these (ms since epoch). */
  asOfMs: number;
}

/** Where a limit is heading at the recent pace. */
export interface Forecast {
  /** Seconds since epoch; null = it lasts until the reset. */
  runsOutAt: number | null;
  /** Close enough to interrupt the user. */
  warn: boolean;
}

export interface LiveDto {
  connected: boolean;
  serverOk: boolean;
  serverError: string | null;
  claudeFound: boolean;
  /** The one the crab acts out. */
  session: LiveSession | null;
  /** All of them, in the order they turned up. */
  sessions: LiveSession[];
  usage: Usage | null;
  /** Null until there's enough to go on. */
  fiveHourForecast: Forecast | null;
  sevenDayForecast: Forecast | null;
  /** Claude Code has run Scuttle's status line (true in a terminal, false in the desktop app). */
  statuslineSeen: boolean;
}
