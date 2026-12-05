import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { MascotPack, MascotState, PackState, StateAsset, Walk } from "../types";
import { CRAB_H, CRAB_W, PALETTE, crabAnimation } from "./crabSprite";

/** Box the mascot is drawn in (logical px). Matches CRAB_LOGICAL on the Rust side. */
export const BOX = 64;
/** Max art height, leaving headroom for bounces and speech bubbles. */
const ART_MAX_H = 46;

/** Which pack animation each app state uses. */
function packStateFor(state: MascotState, walk: Walk): PackState {
  if (walk.moving) return "walk";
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

/** The built-in crab, drawn pixel by pixel onto a canvas. */
function CrabCanvas({ state, walk }: { state: MascotState; walk: Walk }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const animState: MascotState = walk.moving ? "working" : state;

  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    const { frames, fps } = crabAnimation(animState);
    let i = 0;
    const draw = () => {
      ctx.clearRect(0, 0, CRAB_W, CRAB_H);
      frames[i % frames.length].forEach((row, y) =>
        [...row].forEach((c, x) => {
          if (c === ".") return;
          ctx.fillStyle = PALETTE[c];
          ctx.fillRect(x, y, 1, 1);
        }),
      );
      i++;
    };
    draw();
    const t = window.setInterval(draw, 1000 / fps);
    return () => window.clearInterval(t);
  }, [animState]);

  return (
    <canvas
      ref={ref}
      width={CRAB_W}
      height={CRAB_H}
      className="pixelated"
      style={{ width: CRAB_W * 2, height: CRAB_H * 2 }}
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

export function Mascot({ pack, state, walk }: { pack: MascotPack | null; state: MascotState; walk: Walk }) {
  // Auto-flip: art faces `pack.facing`; mirror it when walking the other way.
  const flip =
    !!pack &&
    !pack.builtin &&
    pack.autoFlip &&
    walk.moving &&
    (walk.facingLeft ? pack.facing === "right" : pack.facing === "left");

  return (
    <div className={`mascot state-${state}${walk.moving ? " moving" : ""}`} style={{ width: BOX, height: BOX }}>
      <div className="mascot-motion">
        <div className="mascot-art" style={{ transform: flip ? "scaleX(-1)" : undefined }}>
          {!pack || pack.builtin ? <CrabCanvas state={state} walk={walk} /> : <PackSprite pack={pack} state={state} walk={walk} />}
        </div>
      </div>
      {state === "waiting" && <div className="bubble alert">!</div>}
      {state === "sleeping" && <div className="bubble zzz">z</div>}
      {state === "done" && (
        <div className="sparkles" aria-hidden>
          <i /> <i /> <i /> <i />
        </div>
      )}
    </div>
  );
}
