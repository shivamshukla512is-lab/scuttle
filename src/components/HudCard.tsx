import { forwardRef, useEffect, useState } from "react";
import { MASCOT_STATES, type Forecast, type LiveDto, type LiveSession, type MascotState, type PendingApproval } from "../types";
import { PixelIcon } from "./PixelIcon";

/** The card's first line, in plain words. */
const HEADLINE: Record<MascotState, string> = {
  idle: "Idle",
  thinking: "Thinking",
  working: "Working",
  waiting: "Waiting for you",
  done: "Done",
  error: "Something went wrong",
  sleeping: "Asleep",
};

function fmtTokens(n: number | null | undefined): string {
  if (n == null) return "–";
  if (n >= 1_000_000) return `${+(n / 1_000_000).toFixed(n >= 10_000_000 ? 0 : 1)}M`;
  if (n >= 10_000) return `${Math.round(n / 1000)}k`;
  if (n >= 1000) return `${+(n / 1000).toFixed(1)}k`;
  return `${n}`;
}

/** "5:10 AM" for the next 12 hours, "Sun 5:00 AM" for later in the week. */
function fmtReset(epochSec: number | null): string | null {
  if (!epochSec) return null;
  const d = new Date(epochSec * 1000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const soon = d.getTime() - Date.now() < 12 * 3600 * 1000;
  return soon ? time : `${d.toLocaleDateString([], { weekday: "short" })} ${time}`;
}

/** A bar made of square blocks, on the same pixel grid as the crab. */
function PixelBar({ pct, tone }: { pct: number; tone?: "warn" | "danger" }) {
  const blocks = 20;
  const filled = Math.max(pct > 0 ? 1 : 0, Math.round((Math.min(100, pct) / 100) * blocks));
  return (
    <span className={`pixelbar${tone ? ` ${tone}` : ""}`} role="meter" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
      {Array.from({ length: blocks }, (_, i) => (
        <i key={i} className={i < filled ? "on" : undefined} />
      ))}
    </span>
  );
}

/** "On pace to hit your 5-hour limit around 3:40 PM.", or null when the limit lasts. */
function forecastText(name: string, used: number | null | undefined, f: Forecast | null | undefined): string | null {
  if (!f?.runsOutAt) return null;
  if ((used ?? 0) >= 100) return `You've hit your ${name} limit.`;
  return `On pace to hit your ${name} limit around ${fmtReset(f.runsOutAt)}.`;
}

/** Must match MAX_QUEUED and MAX_TASK_CHARS in live.rs. */
const MAX_QUEUED = 5;
const MAX_TASK_CHARS = 4000;

/** Usage older than this gets a time next to it. */
const OLD_USAGE_MS = 10 * 60 * 1000;

const toneFor = (pct: number) => (pct >= 90 ? "danger" : pct >= 75 ? "warn" : undefined);

/** Seconds until Scuttle hands a held permission request back to Claude Code. */
function useCountdown(expiresMs: number | null | undefined): number | null {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!expiresMs) return;
    const t = window.setInterval(() => setNow(Date.now()), 500);
    return () => window.clearInterval(t);
  }, [expiresMs]);
  return expiresMs ? Math.max(0, Math.ceil((expiresMs - now) / 1000)) : null;
}

/** What a session is up to, in one line. */
function describe(s: LiveSession): string {
  const [p] = s.pending;
  if (p) return p.tool === "Question" ? "Has a question for you" : `Wants to use ${p.tool}`;
  if (s.state === "working" && s.activity) return s.activity;
  return s.said ?? HEADLINE[s.state];
}

/** True once a request has been on screen long enough to be a deliberate choice, so a second
 *  click meant for the last request can't answer the next one. */
function useSettled(id: string | undefined): boolean {
  const [settled, setSettled] = useState<string>();
  useEffect(() => {
    const t = window.setTimeout(() => setSettled(id), 600);
    return () => window.clearTimeout(t);
  }, [id]);
  return settled === id;
}

interface Props {
  state: MascotState;
  live: LiveDto | null;
  /** The session on the card. */
  session: LiveSession | null;
  onSelect: (id: string) => void;
  /** Debug buttons are overriding the real state. */
  overridden: boolean;
  approval: (PendingApproval & { project: string }) | null;
  /** How many requests are waiting, this one included. */
  waiting: number;
  debug: boolean;
  growUp: boolean;
  style: React.CSSProperties;
  /** The last thing that went wrong, in plain words. */
  error: string | null;
  onConnect: () => void;
  onSettings: () => void;
  onDecide: (id: string, decision: "allow" | "deny" | "ask") => void;
  onDismissApproval: () => void;
  /** What's typed in the next-task box. */
  draft: string;
  onDraft: (text: string) => void;
  onQueue: () => void;
  onUnqueue: (index: number, task: string) => void;
  /** Copy a lined-up message and open the Claude app to paste it. */
  onCopy: (index: number, task: string) => void;
  onOpenApp: () => void;
  onDebugState: (s: MascotState | null) => void;
  onDebugApproval: () => void;
}

export const HudCard = forwardRef<HTMLDivElement, Props>(function HudCard(
  { state, live, session: s, onSelect, overridden, approval, waiting, debug, growUp, style, error, onConnect, onSettings, onDecide, onDismissApproval, draft, onDraft, onQueue, onUnqueue, onCopy, onOpenApp, onDebugState, onDebugApproval },
  ref,
) {
  const secondsLeft = useCountdown(approval?.approvalId ? approval.expiresMs : null);
  const canDecide = !!approval?.approvalId && secondsLeft !== 0;

  const used = s?.contextUsed ?? null;
  const max = s?.contextMax ?? null;
  const ctxPct = Math.min(100, s?.contextPct ?? (used != null && max ? (used / max) * 100 : 0));
  const u = live?.usage ?? null;
  const settled = useSettled(approval?.id);
  const sessions = live?.sessions ?? [];
  const now = s && !overridden && !s.pending.length ? (s.state === "working" ? s.activity : s.said) : null;

  const forecasts = [
    { text: forecastText("5-hour", u?.fiveHourUsed, live?.fiveHourForecast), warn: live?.fiveHourForecast?.warn },
    { text: forecastText("weekly", u?.sevenDayUsed, live?.sevenDayForecast), warn: live?.sevenDayForecast?.warn },
  ].filter((f) => f.text);

  const oldSince = !!u?.asOfMs && Date.now() - u.asOfMs > OLD_USAGE_MS;

  const queued = s?.queued ?? [];
  const busy = s?.state === "thinking" || s?.state === "working" || s?.state === "waiting";
  // Only offered while Claude is busy: a task can only be handed over when it finishes something.
  // The desktop app can't be handed anything, so there we keep your next message ready to paste.
  const canQueue = busy && (!!s?.app || (!!live?.connected && !!s?.hooked));

  const mood = overridden || !s ? state : s.state;
  const headline = HEADLINE[mood] + (s?.project ? ` in ${s.project}` : "");
  const modelLine = [s?.model, s?.effort && `${s.effort} effort`, s?.written && `${fmtTokens(s.written)} tokens written`]
    .filter(Boolean)
    .join(", ");

  return (
    <div ref={ref} className={`card ${growUp ? "from-below" : "from-above"}`} style={style}>
      <header className="head">
        <i className={`mark state-${mood}`} aria-hidden />
        <h1>{headline}</h1>
        {overridden && <span className="aside">preview</span>}
        <button className="icon" aria-label="Settings" title="Settings" onClick={onSettings}>
          <PixelIcon name="gear" />
        </button>
      </header>
      {modelLine && <p className="sub">{modelLine}</p>}
      {now && <p className="now" title={now}>{now}</p>}

      {s?.app && s.state === "waiting" && !overridden && (
        <section className="ask live">
          <p className="ask-title">Claude needs an answer from you</p>
          <div className="actions">
            <button className="btn primary" onClick={onOpenApp}>
              Open Claude
            </button>
          </div>
        </section>
      )}

      {approval && (
        <section className={`ask${canDecide ? " live" : ""}`}>
          <p className="ask-title">
            {approval.tool === "Question" ? "Claude has a question" : `Claude wants to use ${approval.tool}`}
            {approval.project && sessions.length > 1 && ` in ${approval.project}`}
            {waiting > 1 && <span className="aside">1 of {waiting}</span>}
          </p>
          {approval.detail &&
            (approval.tool === "Question" ? (
              <p className="question">{approval.detail}</p>
            ) : (
              <code key={approval.id} className="cmd" tabIndex={0}>
                {approval.detail}
              </code>
            ))}
          {canDecide ? (
            <div className="actions">
              <button className="btn primary" disabled={!settled} onClick={() => onDecide(approval.approvalId!, "allow")}>
                Allow
              </button>
              <button className="btn" disabled={!settled} onClick={() => onDecide(approval.approvalId!, "deny")}>
                Deny
              </button>
              <button className="link" title="Let Claude Code ask you itself" onClick={() => onDecide(approval.approvalId!, "ask")}>
                Answer in Claude{secondsLeft != null ? ` (${secondsLeft}s)` : ""}
              </button>
            </div>
          ) : (
            <div className="actions">
              <span className="quiet small">Answer it in Claude Code.</span>
              <button className="link" onClick={onDismissApproval}>
                Hide
              </button>
            </div>
          )}
        </section>
      )}

      {s ? (
        <dl className="rows">
          {!s.app && (
            <>
              <dt>Context</dt>
              {max ? (
                <>
                  <dd className="bar-cell">
                    <PixelBar pct={ctxPct} tone={toneFor(ctxPct)} />
                  </dd>
                  <dd className="num">
                    {fmtTokens(used)} of {fmtTokens(max)}
                  </dd>
                </>
              ) : (
                <dd className="num wide" title="Claude Code reports the window size after its next reply">
                  {fmtTokens(used)} used
                </dd>
              )}
            </>
          )}

          {u?.fiveHourUsed != null && (
            <>
              <dt>5-hour</dt>
              <dd className="bar-cell">
                <PixelBar pct={u.fiveHourUsed} tone={toneFor(u.fiveHourUsed)} />
              </dd>
              <dd className="num" title={fmtReset(u.fiveHourResets) ? `Resets ${fmtReset(u.fiveHourResets)}` : undefined}>
                {Math.round(u.fiveHourUsed)}% used
              </dd>
            </>
          )}
          {u?.sevenDayUsed != null && (
            <>
              <dt>Week</dt>
              <dd className="bar-cell">
                <PixelBar pct={u.sevenDayUsed} tone={toneFor(u.sevenDayUsed)} />
              </dd>
              <dd className="num" title={fmtReset(u.sevenDayResets) ? `Resets ${fmtReset(u.sevenDayResets)}` : undefined}>
                {Math.round(u.sevenDayUsed)}% used
              </dd>
            </>
          )}

        </dl>
      ) : (
        <p className="quiet">
          {live && !live.serverOk && live.serverError
            ? live.serverError
            : !live?.claudeFound
              ? "Run a task in Claude Code and I'll show it here."
              : "No Claude Code session right now. Start one and I'll show it here."}
        </p>
      )}

      {s && forecasts.map((f) => (
        <p key={f.text} className={`forecast${f.warn ? " warn" : ""}`}>{f.text}</p>
      ))}
      {u?.fiveHourResets && s && (
        <p className="quiet small">5-hour limit resets {fmtReset(u.fiveHourResets)}.</p>
      )}
      {s && !u && !live?.statuslineSeen && (
        <p className="quiet small">Usage limits show up once Claude Code is installed and signed in.</p>
      )}
      {s && u && oldSince && <p className="quiet small">Usage as of {fmtReset(u.asOfMs / 1000)}.</p>}
      {s?.app && <p className="quiet small">Claude doesn't share context or token counts for this.</p>}

      {error && <p className="problem" role="alert">{error}</p>}
      {live && !live.connected && (
        <div className="connect">
          <p className="quiet">
            {s?.app ? "Connect to follow Claude Code too." : s && !s.hooked ? "These numbers come from the session log. Connect to see what Claude is doing live." : "Connect to see what Claude is doing live."}
          </p>
          <button className="btn primary" onClick={onConnect}>
            Connect
          </button>
        </div>
      )}

      {s && sessions.length > 1 && (
        <section className="sessions" aria-label="Claude sessions">
          {sessions.map((o) => (
            <button key={o.id} aria-pressed={o.id === s.id} title={describe(o)} onClick={() => onSelect(o.id)}>
              <i className={`mark state-${o.state}`} aria-hidden />
              <b>{o.project || "Claude"}</b>
              <span>{describe(o)}</span>
            </button>
          ))}
        </section>
      )}

      {s && (canQueue || queued.length > 0) && (
        <section className="next" key={s.id /* a session switch must not redirect typing */}>
          <p className="next-title">Up next{s.project && !s.app ? ` in ${s.project}` : ""}</p>
          {queued.length > 0 && (
            <ol>
              {queued.map((task, i) => (
                <li key={`${i}:${task}`}>
                  <span title={task}>{task}</span>
                  {s.app && !busy && (
                    <button className="btn" title="Copies it and opens the Claude app" onClick={() => onCopy(i, task)}>
                      Copy
                    </button>
                  )}
                  <button className="link" aria-label={`Remove: ${task}`} onClick={() => onUnqueue(i, task)}>
                    Remove
                  </button>
                </li>
              ))}
            </ol>
          )}
          {s.app ? (
            <p className="quiet small">
              {busy ? "Scuttle can't send this for you. When Claude is done, copy it from here." : "Claude is done. Press Copy, then paste it in the chat."}
            </p>
          ) : (
            !busy && <p className="quiet small">Claude is idle. This starts after its next reply.</p>
          )}
          {canQueue && queued.length < MAX_QUEUED && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                onQueue();
              }}
            >
              <input
                value={draft}
                maxLength={MAX_TASK_CHARS}
                placeholder={s.app ? "Your next message to Claude" : "What should Claude do after this?"}
                aria-label="Next task"
                onChange={(e) => onDraft(e.target.value)}
              />
              <button className="btn" disabled={!draft.trim()}>
                Add
              </button>
            </form>
          )}
        </section>
      )}

      {debug && (
        <footer className="debug">
          <span className="quiet small">Preview</span>
          <button className={`tog${!overridden ? " on" : ""}`} onClick={() => onDebugState(null)}>
            live
          </button>
          {MASCOT_STATES.map((m) => (
            <button key={m} className={`tog${overridden && m === state ? " on" : ""}`} onClick={() => onDebugState(m)}>
              {m}
            </button>
          ))}
          <button className="tog" onClick={onDebugApproval}>
            prompt
          </button>
        </footer>
      )}
    </div>
  );
});
