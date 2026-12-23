import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Mascot } from "./mascot/Mascot";
import { WAKING } from "./mascot/crabMoves";
import { HudCard } from "./components/HudCard";
import { SettingsCard, type Editable } from "./components/SettingsCard";
import type { Layout, LiveDto, LiveSession, MascotPack, MascotState, PendingApproval, Settings, Walk, Gaze } from "./types";

/** Matches CARD_LOGICAL in lib.rs. */
const CARD_W = 360;
const CARD_GAP = 6;
const DRAG_THRESHOLD = 4;
/** A limit warning closes itself after this long, unless you're using the card. */
const WARNING_MS = 15_000;
/** How long a card that opened by itself stays once Claude no longer needs you. */
const PEEK_LINGER_MS = 1500;

/** Running inside Tauri, or just `npm run dev` in a browser (for UI work)? */
const IN_TAURI = "__TAURI_INTERNALS__" in window;

// Used by the debug "+ approval" button, and as sample data in the browser preview.
const FAKE_APPROVAL: PendingApproval = { id: "fake", tool: "Bash", detail: "npm run build && npm test", approvalId: null };
const previewSession = (id: string, more: Partial<LiveSession>): LiveSession => ({
  id, project: id, state: "working", model: "Opus 5.5", effort: "medium",
  contextUsed: 163_000, contextMax: 200_000, written: 83_000, costUsd: null, pending: [],
  activity: null, said: null, queued: [], hooked: true, app: false, updatedMs: 0, ...more,
});
const PREVIEW_SESSIONS = [
  previewSession("scuttle", { activity: "Editing HudCard.tsx", queued: ["Update the README with the new screenshots"] }),
  previewSession("homework-helper", {
    state: "waiting",
    pending: [{
      id: "p1", tool: "Bash", approvalId: "p1", expiresMs: Date.now() + 30_000,
      detail: "git add -A && git commit -m \"Add the quiz page\"\nnpm run build -- --mode production --base /homework-helper/\nrm -rf old-build",
    }],
  }),
  previewSession("Crab story with 12 legs", { app: true, state: "waiting", queued: ["Now make the crab a pirate"] }),
  previewSession("robot-arm", { state: "idle", said: "The gripper now closes at half speed, and all 12 tests pass." }),
];
const PREVIEW_LIVE: LiveDto = {
  connected: true,
  serverOk: true,
  serverError: null,
  claudeFound: true,
  session: PREVIEW_SESSIONS[1],
  sessions: PREVIEW_SESSIONS,
  statuslineSeen: true,
  fiveHourForecast: { runsOutAt: Date.now() / 1000 + 40 * 60, warn: true },
  sevenDayForecast: { runsOutAt: null, warn: false },
  usage: { fiveHourUsed: 78, fiveHourResets: Date.now() / 1000 + 7200, sevenDayUsed: 61, sevenDayResets: Date.now() / 1000 + 3 * 86400, asOfMs: Date.now() },
};

/** Used until Rust answers, and in the browser preview so the card can be designed without it. */
const INITIAL: Layout = {
  expanded: false, growUp: true, growLeft: true,
  crabX: 14 + CARD_W - 64, crabY: IN_TAURI ? 0 : 700, crabSize: 64, cardMaxH: 680,
};
const INITIAL_SETTINGS: Settings = {
  autoPeek: true, activeMascot: "crab", debug: !IN_TAURI, approvals: true, followApp: true,
  crabSize: "small", wander: true, theme: "auto", sound: "off", limitWarnings: true, hideInFullscreen: true,
  claudeConnected: true, startWithWindows: false, mascots: [{ id: "crab", name: "Scuttle the crab" }], version: IN_TAURI ? "" : "dev",
};

export default function App() {
  const [layout, setLayout] = useState<Layout>(INITIAL);
  const [settings, setSettings] = useState<Settings>(INITIAL_SETTINGS);
  const [pack, setPack] = useState<MascotPack | null>(null);
  const [live, setLive] = useState<LiveDto | null>(IN_TAURI ? null : PREVIEW_LIVE);
  /** Debug buttons override the live state until "live" is clicked. */
  const [override, setOverride] = useState<MascotState | null>(null);
  const [fakeApproval, setFakeApproval] = useState(false);
  /** Prompts the user hid, so they don't keep popping back. */
  const [hidden, setHidden] = useState<string[]>([]);
  /** The session on the card. It stays put while the card is open, whatever the others do. */
  const [shownId, setShownId] = useState<string | null>(null);
  /** Half-typed next tasks, per session, so they survive closing the card or switching sessions. */
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [walk, setWalk] = useState<Walk>({ mode: "still", facingLeft: true });
  const [gaze, setGaze] = useState<Gaze>({ x: 0, y: 0 });
  /** Ducked out of sight. Starts that way, so the crab climbs up when Scuttle opens. */
  const [away, setAway] = useState(IN_TAURI);
  const [wantOpen, setWantOpen] = useState(!IN_TAURI);
  const [inSettings, setInSettings] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const cardRef = useRef<HTMLDivElement>(null);
  const lastBlurClose = useRef(0);
  const drag = useRef<{ x: number; y: number; grabX: number; grabY: number; dragging: boolean } | null>(null);

  // ── Initial load + events from Rust ────────────────────────────────────────
  const loadPack = useCallback(() => {
    if (IN_TAURI) invoke<MascotPack>("get_mascot").then(setPack);
  }, []);

  useEffect(() => {
    if (!IN_TAURI) return;
    invoke<Layout>("get_layout").then(setLayout);
    invoke<Settings>("get_settings").then(setSettings);
    invoke<LiveDto>("get_live").then(setLive);
    loadPack();
    const unlisten = [
      listen<Layout>("layout", (e) => setLayout(e.payload)),
      listen<Settings>("settings", (e) => setSettings(e.payload)),
      listen("mascot-changed", loadPack),
      listen<Walk>("walk", (e) => setWalk(e.payload)),
      listen<Gaze>("gaze", (e) => setGaze(e.payload)),
      listen<boolean>("away", (e) => setAway(e.payload)),
      listen<LiveDto>("live", (e) => setLive(e.payload)),
      listen("toggle-card", () => {
        // A tray click first blurs the window (closing the card); don't immediately reopen it.
        if (Date.now() - lastBlurClose.current < 300) return;
        setWantOpen((o) => !o);
      }),
      listen<boolean>("open-card", (e) => {
        peeked.current = false;
        setInSettings(e.payload);
        setWantOpen(true);
      }),
      getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        if (!focused) {
          setWantOpen((open) => {
            if (open) lastBlurClose.current = Date.now();
            return false;
          });
        }
      }),
    ];
    Promise.all(unlisten).then(() => invoke("ui_ready"));
    return () => unlisten.forEach((p) => p.then((f) => f()));
  }, [loadPack]);

  // What the mascot shows: debug override, else the live session, else asleep.
  const liveState: MascotState = live?.session?.state ?? "sleeping";
  const state: MascotState = override ?? liveState;
  const sessions = live?.sessions ?? [];
  const shown = sessions.find((s) => s.id === shownId) ?? live?.session ?? null;
  const sessionId = shown?.id ?? "";

  // Everything waiting for you, in any session. Ones you can answer here come first, then oldest
  // first, so a new request never takes the place of the one you're reading.
  const asks = sessions
    .flatMap((s) => s.pending.map((p) => ({ ...p, project: s.project })))
    .filter((p) => !hidden.includes(p.id))
    .sort((a, b) => Number(!a.approvalId) - Number(!b.approvalId) || (a.expiresMs ?? 0) - (b.expiresMs ?? 0));
  const ask = fakeApproval ? { ...FAKE_APPROVAL, project: "" } : override ? null : (asks[0] ?? null);
  /** Changes when there's something new to answer. */
  const answerable = asks.filter((p) => p.approvalId).map((p) => p.approvalId).join();

  useEffect(() => {
    if (wantOpen) return;
    setInSettings(false);
    setProblem(null);
  }, [wantOpen]);

  // Someone's waiting on an answer, and that only stays up for so long: leave the settings.
  useEffect(() => {
    if (answerable) setInSettings(false);
  }, [answerable]);

  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme;
  }, [settings.theme]);

  useEffect(() => {
    if (!wantOpen) setShownId(null);
    else if (sessionId && shownId !== sessionId) setShownId(sessionId);
  }, [wantOpen, sessionId, shownId]);

  // ── Tell Rust what the mascot is doing (walk along the taskbar / stay visible over fullscreen) ──
  const lastState = useRef(state);
  const wokeAt = useRef(-Infinity);
  useEffect(() => {
    if (!IN_TAURI) return;
    if (lastState.current === "sleeping" && state !== "sleeping") wokeAt.current = performance.now();
    lastState.current = state;
    const walking = state === "thinking" || state === "working";
    const alert = state === "waiting" || state === "error";
    // Time to throw the covers off before setting out.
    const wait = wokeAt.current + WAKING * 1000 - performance.now();
    invoke("set_activity", { walking: walking && wait <= 0, alert });
    if (!walking || wait <= 0) return;
    const t = window.setTimeout(() => invoke("set_activity", { walking, alert }), wait);
    return () => window.clearTimeout(t);
  }, [state]);

  // Only for the real thing, never for a previewed mood.
  const finished = liveState === "done" && settings.sound === "done";
  const needed = liveState === "waiting" && settings.sound !== "off";
  useEffect(() => {
    if (IN_TAURI && (finished || needed)) invoke("play_sound");
  }, [finished, needed, answerable]);

  // A previewed "done" celebrates for a few seconds, then hands back to live.
  useEffect(() => {
    if (override !== "done") return;
    const t = window.setTimeout(() => setOverride(null), 3500);
    return () => window.clearTimeout(t);
  }, [override]);

  // Auto-peek: open the card when Claude needs you.
  const peeked = useRef(false);
  useEffect(() => {
    if (state !== "waiting" || !settings.autoPeek) return;
    setWantOpen((open) => {
      if (!open) peeked.current = true;
      return true;
    });
  }, [state, settings.autoPeek, answerable]);

  // Close it again once that's dealt with elsewhere, unless you're using the card.
  useEffect(() => {
    if (state === "waiting" || !peeked.current) return;
    const t = window.setTimeout(() => {
      if (peeked.current && !document.hasFocus()) setWantOpen(false);
      peeked.current = false;
    }, PEEK_LINGER_MS);
    return () => window.clearTimeout(t);
  }, [state]);

  // A chat in the desktop app finished and you have a next message ready: show it.
  const chat = sessions.find((s) => s.app);
  const chatDone = chat?.state === "done" && chat.queued.length > 0;
  useEffect(() => {
    if (!IN_TAURI || !chatDone || !settings.autoPeek) return;
    setWantOpen((open) => {
      if (open) return true;
      setShownId(chat!.id);
      window.setTimeout(() => {
        if (!document.hasFocus() && stateRef.current !== "waiting") setWantOpen(false);
      }, WARNING_MS);
      return true;
    });
  }, [chatDone, settings.autoPeek]);

  // Peek once per limit window when it's about to run out.
  const warned = useRef({ fiveHour: 0, sevenDay: 0 });
  const stateRef = useRef(state);
  stateRef.current = state;
  const fiveHourWarn = !!live?.fiveHourForecast?.warn;
  const sevenDayWarn = !!live?.sevenDayForecast?.warn;
  useEffect(() => {
    if (!IN_TAURI || !settings.limitWarnings) return;
    const isNew = (key: "fiveHour" | "sevenDay", warn: boolean, resets: number | null | undefined) => {
      // Reset times can wobble a little between reports; a new window is hours later.
      if (!warn || !resets || Math.abs(resets - warned.current[key]) < 1800) return false;
      warned.current[key] = resets;
      return true;
    };
    const five = isNew("fiveHour", fiveHourWarn, live?.usage?.fiveHourResets);
    const seven = isNew("sevenDay", sevenDayWarn, live?.usage?.sevenDayResets);
    if (!five && !seven) return;
    setWantOpen((open) => {
      if (!open) {
        window.setTimeout(() => {
          if (!document.hasFocus() && stateRef.current !== "waiting") setWantOpen(false);
        }, WARNING_MS);
      }
      return true;
    });
  }, [fiveHourWarn, sevenDayWarn, live?.usage?.fiveHourResets, live?.usage?.sevenDayResets, settings.limitWarnings]);

  // ── Open/close the card: measure it, then tell Rust how much of the window it needs ──
  useLayoutEffect(() => {
    const el = cardRef.current;
    const sync = () => {
      const h = el?.offsetHeight ?? 0;
      if (!IN_TAURI) return setLayout((l) => ({ ...l, expanded: wantOpen }));
      invoke<Layout>("set_expanded", { expanded: wantOpen, cardH: h }).then(setLayout);
    };
    sync();
    if (!el || !wantOpen) return;
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    return () => ro.disconnect();
  }, [wantOpen, inSettings, !!ask, settings.debug, !!live?.session, !!live?.usage, live?.connected]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setWantOpen(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // ── Click to toggle, drag to move ──────────────────────────────────────────
  const onPointerDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    (e.target as Element).setPointerCapture(e.pointerId);
    drag.current = {
      x: e.screenX, y: e.screenY,
      // Where on the crab you took hold, so it stays under the mouse.
      grabX: e.clientX - layout.crabX, grabY: e.clientY - layout.crabY,
      dragging: false,
    };
  };

  // Rust follows the mouse itself once a drag starts, so all we do is say when.
  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d || d.dragging || !IN_TAURI) return;
    if (Math.hypot(e.screenX - d.x, e.screenY - d.y) < DRAG_THRESHOLD) return;
    d.dragging = true;
    setWantOpen(false);
    invoke("drag_begin", { grabX: d.grabX, grabY: d.grabY });
  };

  // `cancelled`: the pointer was taken away mid-press, so put the crab down but don't open the card.
  const endPress = (cancelled: boolean) => {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    if (d.dragging) invoke<Layout>("drag_end").then(setLayout);
    else if (!cancelled) {
      peeked.current = false;
      setWantOpen((o) => !o);
    }
  };

  const onDecide = async (id: string, decision: "allow" | "deny" | "ask") => {
    if (IN_TAURI) await invoke("decide_approval", { id, decision });
    if (decision !== "ask" && asks.length <= 1) setWantOpen(false);
  };

  const setDraft = (id: string, text: string) => setDrafts((d) => ({ ...d, [id]: text }));

  const onQueue = async () => {
    const task = (drafts[sessionId] ?? "").trim();
    if (!task) return;
    if (!IN_TAURI) {
      setLive((l) => l && {
        ...l,
        sessions: l.sessions.map((s) => (s.id === sessionId ? { ...s, queued: [...s.queued, task] } : s)),
      });
    } else if (!(await invoke<boolean>("queue_task", { session: sessionId, task }))) {
      return; // keep what they typed
    }
    setDraft(sessionId, "");
  };

  const onUnqueue = (index: number, task: string) => {
    if (IN_TAURI) invoke("unqueue_task", { session: sessionId, index, task });
  };

  const openApp = () => {
    if (IN_TAURI) invoke("open_claude_app");
  };

  /** Regular chats can't be handed a message, so put it on the clipboard and open the app. */
  const onCopy = async (index: number, task: string) => {
    await navigator.clipboard.writeText(task);
    onUnqueue(index, task);
    openApp();
  };

  /** Show the change right away, then let Rust save it. If it can't, say so and go back. */
  const change = async (patch: Partial<Settings>, command: string, args?: Record<string, unknown>) => {
    const before = settings;
    setSettings((s) => ({ ...s, ...patch }));
    setProblem(null);
    if (!IN_TAURI) return;
    try {
      await invoke(command, args);
    } catch (e) {
      setSettings(before);
      setProblem(`${e}`);
    }
  };
  const onSet = <K extends keyof Editable>(name: K, value: Editable[K]) => {
    change({ [name]: value }, "set_setting", { name, value });
  };
  const onConnect = (on: boolean) => change({ claudeConnected: on }, on ? "connect_claude" : "disconnect_claude");
  const run = (command: string) => () => {
    if (IN_TAURI) invoke(command);
  };

  const box = layout.crabSize;
  const cardStyle: React.CSSProperties = {
    left: layout.growLeft ? layout.crabX + box - CARD_W : layout.crabX,
    ...(layout.growUp
      ? { bottom: `calc(100% - ${layout.crabY - CARD_GAP}px)` }
      : { top: layout.crabY + box + CARD_GAP }),
    width: CARD_W,
    maxHeight: layout.cardMaxH,
    visibility: wantOpen && layout.expanded ? "visible" : "hidden",
  };

  return (
    <div className={`root${away ? " away" : ""}`}>
      <div
        className="crab-hit"
        style={{ left: layout.crabX, top: layout.crabY, width: box, height: box }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={() => endPress(false)}
        onLostPointerCapture={() => endPress(true)}
        title="Scuttle: click for details, drag to move"
      >
        <Mascot box={box} pack={pack} state={state} walk={walk} gaze={gaze} away={away} />
      </div>

      {wantOpen && inSettings && (
        <SettingsCard
          ref={cardRef}
          settings={settings}
          error={problem}
          growUp={layout.growUp}
          style={cardStyle}
          onSet={onSet}
          onStartWithWindows={(on) => change({ startWithWindows: on }, "set_start_with_windows", { on })}
          onConnect={onConnect}
          onImport={run("import_mascot")}
          onOpenFolder={run("open_mascots_folder")}
          onResetCrab={run("reset_crab")}
          onWebsite={run("open_website")}
          onBack={() => setInSettings(false)}
        />
      )}
      {wantOpen && !inSettings && (
        <HudCard
          ref={cardRef}
          state={state}
          live={live}
          session={shown}
          onSelect={setShownId}
          overridden={override !== null}
          approval={ask}
          waiting={fakeApproval ? 1 : asks.length}
          debug={settings.debug}
          growUp={layout.growUp}
          style={cardStyle}
          error={problem}
          onConnect={() => onConnect(true)}
          onSettings={() => setInSettings(true)}
          onDecide={onDecide}
          draft={drafts[sessionId] ?? ""}
          onDraft={(text) => setDraft(sessionId, text)}
          onQueue={onQueue}
          onUnqueue={onUnqueue}
          onCopy={onCopy}
          onOpenApp={openApp}
          onDismissApproval={() => {
            if (fakeApproval) setFakeApproval(false);
            else if (ask) setHidden((h) => [...h.slice(-50), ask.id]);
          }}
          onDebugState={(m) => {
            setOverride(m);
            setFakeApproval(false);
          }}
          onDebugApproval={() => {
            setOverride("waiting");
            setFakeApproval(true);
          }}
        />
      )}
    </div>
  );
}
