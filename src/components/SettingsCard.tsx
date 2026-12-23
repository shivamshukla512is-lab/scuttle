import { forwardRef, useId } from "react";
import type { Settings } from "../types";
import { PixelIcon } from "./PixelIcon";

/** The settings `set_setting` in lib.rs can change. */
export type Editable = Omit<Settings, "claudeConnected" | "startWithWindows" | "mascots" | "version">;

interface Props {
  settings: Settings;
  /** The last thing that went wrong here, in plain words. */
  error: string | null;
  growUp: boolean;
  style: React.CSSProperties;
  onSet: <K extends keyof Editable>(name: K, value: Editable[K]) => void;
  onStartWithWindows: (on: boolean) => void;
  onConnect: (on: boolean) => void;
  onImport: () => void;
  onOpenFolder: () => void;
  onResetCrab: () => void;
  onWebsite: () => void;
  onBack: () => void;
}

function Switch({ label, hint, on, onChange }: { label: string; hint?: string; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <label className="setting">
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
      <input type="checkbox" role="switch" checked={on} onChange={(e) => onChange(e.target.checked)} />
    </label>
  );
}

function Choice<T extends string>({ label, value, options, onChange }: {
  label: string;
  value: T;
  options: [T, string][];
  onChange: (value: T) => void;
}) {
  const name = useId();
  return (
    <fieldset className="setting choice">
      <legend>{label}</legend>
      <div className="options">
        {options.map(([v, text]) => (
          <label key={v}>
            <input type="radio" name={name} checked={v === value} onChange={() => onChange(v)} />
            <span>{text}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export const SettingsCard = forwardRef<HTMLDivElement, Props>(function SettingsCard(
  { settings: s, error, growUp, style, onSet, onStartWithWindows, onConnect, onImport, onOpenFolder, onResetCrab, onWebsite, onBack },
  ref,
) {
  return (
    <div ref={ref} className={`card settings ${growUp ? "from-below" : "from-above"}`} style={style}>
      <header className="head">
        <button className="icon" aria-label="Back" onClick={onBack}>
          <PixelIcon name="back" />
        </button>
        <h1>Settings</h1>
      </header>
      {error && <p className="problem" role="alert">{error}</p>}

      <h2>The crab</h2>
      {s.mascots.length > 1 && (
        <Choice
          label="Character"
          value={s.activeMascot}
          options={s.mascots.map((m) => [m.id, m.name])}
          onChange={(v) => onSet("activeMascot", v)}
        />
      )}
      <Choice
        label="Size"
        value={s.crabSize}
        options={[["small", "Small"], ["medium", "Medium"], ["large", "Large"]]}
        onChange={(v) => onSet("crabSize", v)}
      />
      <Switch label="Walk around while Claude works" on={s.wander} onChange={(v) => onSet("wander", v)} />
      <Switch label="Let him fly when you throw him" on={s.throwing} onChange={(v) => onSet("throwing", v)} />
      <Switch label="Hide during fullscreen games and videos" on={s.hideInFullscreen} onChange={(v) => onSet("hideInFullscreen", v)} />
      <p className="links">
        <button className="link" onClick={onImport}>Import a character</button>
        <button className="link" onClick={onOpenFolder}>Open their folder</button>
      </p>

      <h2>Getting your attention</h2>
      <Switch label="Open the card when Claude needs you" on={s.autoPeek} onChange={(v) => onSet("autoPeek", v)} />
      <Switch label="Open it before a usage limit runs out" on={s.limitWarnings} onChange={(v) => onSet("limitWarnings", v)} />
      <Choice
        label="Sound"
        value={s.sound}
        options={[["off", "Off"], ["waiting", "Needs you"], ["done", "Needs you or done"]]}
        onChange={(v) => onSet("sound", v)}
      />

      <h2>Claude</h2>
      <div className="setting">
        <span>
          Claude Code
          <small>{s.claudeConnected ? "Connected" : "Not connected"}</small>
        </span>
        <button className={`btn${s.claudeConnected ? "" : " primary"}`} onClick={() => onConnect(!s.claudeConnected)}>
          {s.claudeConnected ? "Disconnect" : "Connect"}
        </button>
      </div>
      <Switch
        label="Allow or Deny from the card"
        on={s.approvals}
        onChange={(v) => onSet("approvals", v)}
      />
      <Switch
        label="Follow the Claude desktop app"
        hint="Looks at its buttons, not your chats"
        on={s.followApp}
        onChange={(v) => onSet("followApp", v)}
      />

      <h2>This computer</h2>
      <Choice
        label="Colors"
        value={s.theme}
        options={[["auto", "Like Windows"], ["light", "Light"], ["dark", "Dark"]]}
        onChange={(v) => onSet("theme", v)}
      />
      <Switch label="Start with Windows" on={s.startWithWindows} onChange={onStartWithWindows} />
      <Switch label="Show buttons to try each mood" on={s.debug} onChange={(v) => onSet("debug", v)} />
      <p className="links">
        <button className="link" onClick={onResetCrab}>Put the crab back on the taskbar</button>
      </p>

      <p className="quiet small about">
        Scuttle {s.version}. Fan-made, not by Anthropic.
        <button className="link" onClick={onWebsite}>GitHub</button>
      </p>
    </div>
  );
});
