import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { Gaze, MascotPack, MascotState, PackState, StateAsset, Walk } from "../types";
import { ART_W, drawCrab } from "./crabSprite";
import { ACTS, Smoother, poseFor } from "./crabMoves";

/** Box the mascot is drawn in (logical px). Matches CRAB_LOGICAL on the Rust side. */
export const BOX = 64;
/** Max height for pack art, leaving headroom for bounces and speech bubbles. */
const ART_MAX_H = 46;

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
function CrabCanvas({ state, walk, gaze }: { state: MascotState; walk: Walk; gaze: Gaze }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const dpr = useDpr();
  const size = Math.round(BOX * dpr);
  // The drawing loop reads the latest of these without restarting.
  const now = useRef({ state, walk, gaze });
  now.current = { state, walk, gaze };
  const pettedAt = useRef<number | null>(null);

  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    const cell = Math.max(1, Math.floor(size / ART_W));
    let timer = 0;
    let drawn = "";
    let mood = now.current.state;
    let moodSince = performance.now() / 1000;
    let landedAt = -10;
    let asleepAt = -10;
    const smoother = new Smoother();
    let wasInAir = false;
    let act: { name: string; since: number } | null = null;
    let actDue = moodSince + 2;

    const tick = () => {
      const t = performance.now() / 1000;
      const { state, walk, gaze } = now.current;
      if (state !== mood) {
        mood = state;
        moodSince = t;
        act = null;
      }
      if (state === "sleeping") asleepAt = t;
      const inAir = walk.mode === "carried" || walk.mode === "fall";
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
        gaze,
        act: act && { name: act.name, p: (t - act.since) / ACTS[act.name].seconds },
        petted: pettedAt.current == null ? null : t - pettedAt.current,
        landed: t - landedAt,
        woke: STILL.matches ? 10 : t - asleepAt,
      }), t);
      const key = JSON.stringify(pose);
      if (key !== drawn) {
        drawn = key;
        drawCrab(ctx, pose, cell);
      }
      timer = window.setTimeout(tick, state === "sleeping" && walk.mode === "still" ? 33 : 16);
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
function SheetSprite({ asset, src, pixelated }: { asset: StateAsset; src: string; pixelated: boolean }) {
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
  const scale = Math.min(ART_MAX_H / size.h, BOX / size.w);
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

function PackSprite({ pack, state, walk }: { pack: MascotPack; state: MascotState; walk: Walk }) {
  const key = packStateFor(state, walk);
  // Rust already fills every state (falling back to idle), but stay defensive.
  const asset = pack.states[key] ?? pack.states.idle ?? pack.states.walk;
  if (!asset) return null;
  const src = convertFileSrc(asset.path);
  if (asset.frames && asset.frames > 0) {
    return <SheetSprite asset={asset} src={src} pixelated={pack.pixelated} />;
  }
  return (
    <img
      src={src}
      alt=""
      draggable={false}
      className={pack.pixelated ? "pixelated" : undefined}
      style={{ maxWidth: BOX, maxHeight: ART_MAX_H, objectFit: "contain" }}
    />
  );
}

/** The user's own art can't act, so it gets simple motion and a speech bubble instead. */
function PackMascot({ pack, state, walk }: { pack: MascotPack; state: MascotState; walk: Walk }) {
  const moving = walk.mode === "walk";
  // Auto-flip: art faces `pack.facing`; mirror it when walking the other way.
  const flip = pack.autoFlip && moving && (walk.facingLeft ? pack.facing === "right" : pack.facing === "left");
  return (
    <>
      <div className={`mascot-motion state-${state}${moving ? " moving" : ""}`}>
        <div className="mascot-art" style={{ transform: flip ? "scaleX(-1)" : undefined }}>
          <PackSprite pack={pack} state={state} walk={walk} />
        </div>
      </div>
      {state === "waiting" && <div className="bubble alert">!</div>}
      {state === "sleeping" && <div className="bubble zzz">z</div>}
    </>
  );
}

export function Mascot({ pack, state, walk, gaze }: { pack: MascotPack | null; state: MascotState; walk: Walk; gaze: Gaze }) {
  return (
    <div className="mascot" style={{ width: BOX, height: BOX }}>
      {!pack || pack.builtin ? (
        <CrabCanvas state={state} walk={walk} gaze={gaze} />
      ) : (
        <PackMascot pack={pack} state={state} walk={walk} />
      )}
    </div>
  );
}
