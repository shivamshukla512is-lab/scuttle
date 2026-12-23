import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { Gaze, MascotPack, MascotState, PackState, StateAsset, Walk } from "../types";
import { ART_W, drawCrab } from "./crabSprite";
import { ACTS, Smoother, Tumble, poseFor } from "./crabMoves";

/** Max height for pack art as a share of the box, leaving headroom for bounces and speech bubbles. */
const ART_MAX_H = 46 / 64;

interface Props {
  /** Side of the square the mascot is drawn in (logical px), from Rust. */
  box: number;
  pack: MascotPack | null;
  state: MascotState;
  walk: Walk;
  gaze: Gaze;
  /** Ducked out of sight. */
  away: boolean;
}
type PackProps = Pick<Props, "box" | "state" | "walk"> & { pack: MascotPack };

/** Which pack animation each app state uses. */
function packStateFor(state: MascotState, walk: Walk): PackState {
  if (walk.mode === "walk") return "walk";
  switch (state) {
    case "thinking":
    case "working":
      return "walk";
    case "waiting":
      return "waiting";
    case "done":
      return "done";
    case "error":
      return "error";
    default:
      return "idle";
  }
}

/** Real screen pixels per CSS pixel; changes when the crab is dropped on another monitor. */
function useDpr(): number {
  const [dpr, setDpr] = useState(window.devicePixelRatio);
  useEffect(() => {
    const update = () => setDpr(window.devicePixelRatio);
    const query = window.matchMedia(`(resolution: ${dpr}dppx)`);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, [dpr]);
  return dpr;
}

/** "Animation effects" is off in Windows: hold each pose still, and only move the legs to walk. */
const STILL = window.matchMedia("(prefers-reduced-motion: reduce)");
const ACT_NAMES = Object.keys(ACTS);
/** Seconds between idle acts. */
const nextBreak = () => 4 + Math.random() * 7;

/** The built-in crab. Every art pixel covers a whole number of screen pixels, so it stays crisp. */
function CrabCanvas({ box, state, walk, gaze, away }: Omit<Props, "pack">) {
  const ref = useRef<HTMLCanvasElement>(null);
  const dpr = useDpr();
  const size = Math.round(box * dpr);
  // The drawing loop reads the latest of these without restarting.
  const now = useRef({ state, walk, gaze, away });
  now.current = { state, walk, gaze, away };
  const pettedAt = useRef<number | null>(null);

  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    const cell = Math.max(1, Math.floor(size / ART_W));
    let timer = 0;
    let drawn = "";
    let drawnAt = 0;
    let mood = now.current.state;
    let moodSince = performance.now() / 1000;
    let landedAt = -10;
    let asleepAt = -10;
    const smoother = new Smoother();
    const tumble = new Tumble();
    let wasInAir = false;
    let mode = now.current.walk.mode;
    let modeSince = moodSince;
    let act: { name: string; since: number } | null = null;
    let actDue = moodSince + 2;

    const tick = () => {
      const t = performance.now() / 1000;
      const { state, walk, gaze, away } = now.current;
      if (state !== mood) {
        mood = state;
        moodSince = t;
        act = null;
      }
      if (state === "sleeping") asleepAt = t;
      const inAir = ["carried", "fall", "thrown", "hit"].includes(walk.mode);
      if (walk.mode !== mode) {
        mode = walk.mode;
        modeSince = t;
      }
      if (wasInAir && !inAir) landedAt = t;
      wasInAir = inAir;

      // Idle crabs find something to do every so often.
      if (act && t - act.since >= ACTS[act.name].seconds) act = null;
      if (act) actDue = t + nextBreak();
      else if (t >= actDue && state === "idle" && walk.mode === "still" && !STILL.matches) {
        act = { name: ACT_NAMES[Math.floor(Math.random() * ACT_NAMES.length)], since: t };
      }

      const pose = smoother.ease(poseFor({
        state,
        t: STILL.matches && walk.mode === "still" ? 5 : t - moodSince,
        walk,
        moved: STILL.matches ? 0 : t - modeSince,
        turn: STILL.matches ? 0 : tumble.step(walk, t),
        gaze,
        act: act && { name: act.name, p: (t - act.since) / ACTS[act.name].seconds },
        petted: pettedAt.current == null ? null : t - pettedAt.current,
        landed: t - landedAt,
        woke: STILL.matches ? 10 : t - asleepAt,
      }), t);
      const key = JSON.stringify(pose);
      if (key !== drawn) {
        drawn = key;
        drawnAt = t;
        drawCrab(ctx, pose, cell);
      }
      // Full speed while he moves; slower once he's held a pose for a bit, and barely when hidden.
      const resting = walk.mode === "still" && t - drawnAt > 0.25;
      timer = window.setTimeout(tick, away && resting ? 250 : resting || (state === "sleeping" && walk.mode === "still") ? 33 : inAir ? 8 : 16);
    };
    tick();
    return () => window.clearTimeout(timer);
  }, [size]);

  return (
    <canvas
      ref={ref}
      width={size}
      height={size}
      style={{ width: size / dpr, height: size / dpr }}
      onPointerEnter={() => (pettedAt.current = performance.now() / 1000)}
      onPointerLeave={() => (pettedAt.current = null)}
    />
  );
}

/** A horizontal sprite sheet: `frames` equal-width frames side by side. */
function SheetSprite({ box, asset, src, pixelated }: { box: number; asset: StateAsset; src: string; pixelated: boolean }) {
  const frames = asset.frames ?? 1;
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const [frame, setFrame] = useState(0);

  useEffect(() => {
    setSize(null);
    setFrame(0);
    const img = new Image();
    img.onload = () => setSize({ w: img.naturalWidth / frames, h: img.naturalHeight });
    img.src = src;
  }, [src, frames]);

  useEffect(() => {
    if (frames < 2) return;
    const t = window.setInterval(() => setFrame((f) => (f + 1) % frames), 1000 / (asset.fps ?? 8));
    return () => window.clearInterval(t);
  }, [frames, asset.fps]);

  if (!size) return null;
  const scale = Math.min((box * ART_MAX_H) / size.h, box / size.w);
  const w = Math.round(size.w * scale);
  const h = Math.round(size.h * scale);
  return (
    <div
      className={pixelated ? "pixelated" : undefined}
      style={{
        width: w,
        height: h,
        backgroundImage: `url("${src}")`,
        backgroundSize: `${w * frames}px ${h}px`,
        backgroundPosition: `${-frame * w}px 0`,
        backgroundRepeat: "no-repeat",
      }}
    />
  );
}

function PackSprite({ box, pack, state, walk }: PackProps) {
  const key = packStateFor(state, walk);
  // Rust already fills every state (falling back to idle), but stay defensive.
  const asset = pack.states[key] ?? pack.states.idle ?? pack.states.walk;
  if (!asset) return null;
  const src = convertFileSrc(asset.path);
  if (asset.frames && asset.frames > 0) {
    return <SheetSprite box={box} asset={asset} src={src} pixelated={pack.pixelated} />;
  }
  return (
    <img
      src={src}
      alt=""
      draggable={false}
      className={pack.pixelated ? "pixelated" : undefined}
      style={{ maxWidth: box, maxHeight: box * ART_MAX_H, objectFit: "contain" }}
    />
  );
}

/** The user's own art can't act, so it gets simple motion and a speech bubble instead. */
function PackMascot({ box, pack, state, walk }: PackProps) {
  const moving = walk.mode === "walk";
  // Auto-flip: art faces `pack.facing`; mirror it when walking the other way.
  const flip = pack.autoFlip && moving && (walk.facingLeft ? pack.facing === "right" : pack.facing === "left");
  const flight = walk.mode === "thrown" || walk.mode === "hit" ? ` ${walk.mode} ${walk.facingLeft ? "leftward" : "rightward"}` : "";
  return (
    <>
      <div className={`mascot-motion state-${state}${moving ? " moving" : ""}${flight}`}>
        <div className="mascot-art" style={{ transform: flip ? "scaleX(-1)" : undefined }}>
          <PackSprite box={box} pack={pack} state={state} walk={walk} />
        </div>
      </div>
      {state === "waiting" && <div className="bubble alert">!</div>}
      {state === "sleeping" && <div className="bubble zzz">z</div>}
    </>
  );
}

export function Mascot({ box, pack, state, walk, gaze, away }: Props) {
  return (
    <div className="mascot" style={{ width: box, height: box }}>
      {!pack || pack.builtin ? (
        <CrabCanvas box={box} state={state} walk={walk} gaze={gaze} away={away} />
      ) : (
        <PackMascot box={box} pack={pack} state={state} walk={walk} />
      )}
    </div>
  );
}
