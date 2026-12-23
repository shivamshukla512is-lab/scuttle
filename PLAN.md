# Scuttle — PLAN.md

> Working name: **Scuttle**, an *unofficial* Claude Code companion for Windows.
> A tiny pixel crab sits on your taskbar and shows what Claude Code is doing. Click it to open a Touch-Bar-style HUD card.

Status: **draft for review.** No code until this plan is approved.

---

## 0. Decisions so far

| Topic | Decision | Why |
|---|---|---|
| Stack | Tauri v2 + React + TypeScript (Vite), Rust backend | Uses Windows' built-in WebView2, so the `.exe` stays small (target under 10 MB) and light on RAM |
| Mascot | **Original pixel crab**, our own palette and sprites | The mascot in the reference photo is Anthropic's. An original character keeps the repo safe to publish and gives the project its own identity |
| Branding | "for Claude Code" used only as a description, with a clear "unofficial, not affiliated with Anthropic" note in the README and About menu | Avoids looking like an official product |
| Which Claude it tracks | **Claude Code sessions only**: the CLI in a terminal *and* the Code tab in the Claude desktop app. Both read `%USERPROFILE%\.claude\settings.json`. | Normal Claude chats (web or the desktop app's chat tab) don't write anything locally, so no overlay can read them |
| Inspiration | The existing macOS Touch Bar Claude display gets credited by name and link in the README | It's the honest thing to do, and reviewers notice |

---

## 1. Architecture

```
            Claude Code (CLI or Desktop "Code" tab)
                 │                        │
     HTTP hooks  │                        │ writes transcript
 (SessionStart,  │                        ▼
  PreToolUse,    │          %USERPROFILE%\.claude\projects\<project>\<session>.jsonl
  PermissionReq, │                        │
  Stop, ...)     ▼                        │ file watcher (tail new lines)
   ┌──────────────────────────────────────┴───────────────────────┐
   │  Rust core (src-tauri)                                       │
   │  ├─ hook_server   127.0.0.1:<port>  → receives hook JSON     │
   │  ├─ transcript    tails .jsonl → model, tokens, context      │
   │  ├─ status_tap    (optional) receives statusLine JSON        │
   │  ├─ state         per-session state machine + "active" pick  │
   │  ├─ approvals     holds PermissionRequest until user decides │
   │  ├─ win_position  taskbar/work-area/DPI math (Win32)         │
   │  └─ tray          tray icon + menu                           │
   └───────────────────────────┬──────────────────────────────────┘
                               │ Tauri events  (hud://state, hud://approval)
                               ▼
   ┌──────────────────────────────────────────────────────────────┐
   │  React UI (one transparent, frameless, always-on-top window)  │
   │  ├─ <Crab/>        sprite animations per state               │
   │  ├─ <HudCard/>     model · effort, context bar, tokens, cost │
   │  ├─ <ApprovalCard/> Allow / Deny / "Answer in Claude"        │
   │  └─ <DebugPanel/>  buttons to force each state (dev builds)  │
   └──────────────────────────────────────────────────────────────┘
```

**Key idea:** hooks tell us *what is happening* (events, instant), and the transcript tells us *the numbers* (tokens, model). The optional status-line tap gives exact context % and cost when it's available.

---

## 2. Windows window strategy

### Window setup (Tauri config + Win32)
- `transparent: true`, `decorations: false`, `alwaysOnTop: true`, `resizable: false`, `shadow: false`.
- `skipTaskbar: true`, plus the `WS_EX_TOOLWINDOW` extended style (set via the `windows` crate) so it's **hidden from the taskbar and Alt+Tab**.
- Add `WS_EX_NOACTIVATE` while collapsed so clicking the crab doesn't steal focus from your terminal. Remove it while the card is open so buttons work normally.

### Finding the perch spot
1. `SHAppBarMessage(ABM_GETTASKBARPOS)` gives the taskbar rectangle and **which edge** it's on (bottom, top, left or right).
2. `MonitorFromRect` + `GetMonitorInfoW` gives that monitor's **work area** (`rcWork`, the screen minus the taskbar).
3. Default perch (taskbar at the bottom): crab's feet at `rcWork.bottom`, x = `rcWork.right − trayOffset − crabWidth`. That puts it just left of the clock/tray, standing on the taskbar's top edge.
4. Taskbar on the top, left or right: perch on the matching inner edge, with the crab rotated or flipped.
5. **DPI:** the app declares Per-Monitor-V2 DPI awareness. All math is done in physical pixels from Win32, then converted with the monitor's scale factor (`GetDpiForMonitor`), so it's correct at 100%, 125%, 150% and on mixed-DPI setups.

### Staying correct when things change
Re-run the perch math on `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, `WM_SETTINGCHANGE` (taskbar moved or resized), and a light 2-second safety poll.
- **Taskbar auto-hide:** detected via `ABM_GETSTATE`. The crab perches on the screen edge and hops up when the taskbar slides in.
- **Fullscreen apps and games:** the front window on the crab's own monitor is checked, and the crab ducks away while it is fullscreen, unless it's in an alert state.
- **Topmost drift:** Windows sometimes drops topmost windows behind the taskbar after a taskbar click, so topmost is re-asserted with `SetWindowPos(HWND_TOPMOST, …, SWP_NOACTIVATE)` on focus changes.

### Dragging and snapping
- Drag via a custom handler (`startDragging()` on mouse-down over the crab).
- On release: if within **24 px** (DPI-scaled) of a screen or work-area edge, snap to it. If near the taskbar's top edge, snap back to "perched" mode.
- Position is saved per monitor in `%APPDATA%\Scuttle\config.json`. **Tray → Reset Position** clears it.

### Expanding the card
- One window that **grows upward**. Window height and y-position change in a single `SetWindowPos` call so the crab's feet never jitter, and CSS handles the fade/slide animation inside.
- The card opens upward when perched at the bottom, downward when dragged near the top of the screen, and sideways when there's no room.
- Collapsed window ≈ 48×48 logical px, expanded ≈ 360×220. Keeping the window tight to its content means we don't need click-through tricks.
- `Esc`, clicking outside, or clicking the crab again collapses it.

### Tray icon
Tauri v2 tray API. Menu items:
- Show/Hide crab
- Reset Position
- ✓ Auto-peek on interruptions
- Connect / Disconnect Claude Code
- Start with Windows
- About (unofficial notice)
- Quit

Left-click on the tray icon toggles the card.

---

## 3. Reading Claude Code's data on Windows

Everything is local. No API keys, and nothing leaves the PC.

### 3a. Hooks (primary source, V2)
Claude Code supports **HTTP hooks**: it POSTs each event's JSON to a URL. We register hooks pointing at Scuttle's local server, so **no helper script or extra exe is needed**. Every event includes `session_id`, `transcript_path`, `cwd`, `permission_mode`, `effort.level` and `hook_event_name`.

**Connect button:** Scuttle edits `%USERPROFILE%\.claude\settings.json` only when you click **Connect** (with a confirmation). It:
- backs the file up to `settings.json.scuttle-backup`,
- **merges** in entries marked as Scuttle's, without touching your other settings,
- and **Disconnect** removes exactly those entries.

If Scuttle isn't running, Claude Code treats the failed hook call as a non-blocking error and carries on normally, so you're never stuck.

**Events mapped to crab states:**

| Hook event(s) | Crab state |
|---|---|
| `SessionStart` | Idle (wakes up) |
| `UserPromptSubmit` | Thinking (glow) |
| `PreToolUse`, `PostToolUse`, `SubagentStart` | Working (scuttling sideways) |
| `PermissionRequest`, `Elicitation`, `Notification` (permission or idle prompt) | Waiting (claws up, bounce, optional auto-peek) |
| `Stop` | Done (claw-clap jump, ~3 s), then Idle |
| `StopFailure`, `PostToolUseFailure` (repeated) | Error (dizzy, red tint) |
| `PreCompact` / `PostCompact` | Working (with a "compacting" label) |
| `SessionEnd`, or no events for 10 min | Sleeping |

### 3b. Transcript tailing (numbers, V2)
- Watch `%USERPROFILE%\.claude\projects\**\*.jsonl` with the `notify` crate, and read only newly appended bytes.
- Assistant entries carry `message.model` and `message.usage` (`input_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens`, `output_tokens`).
  - **Context used** = input + cache_creation + cache_read from the latest assistant message.
  - **Written** = running sum of `output_tokens`.
  - **Context max** = 200k by default, 1M for extended-context models (looked up from the model id, overridden by the status tap when present).
- ⚠️ This file format is internal and undocumented, so the parser is **defensive**: unknown lines are skipped, nothing crashes, and it's tested against saved sample files.

### 3c. Status-line tap (optional, exact numbers)
Claude Code's `statusLine` command receives documented JSON on stdin: `model.display_name`, `effort.level`, `context_window.used_percentage`, `context_window.context_window_size`, `cost.total_cost_usd`, `rate_limits.*`. Scuttle can install a tiny status-line command that forwards that JSON to the HUD and still prints a normal status line. If you already have a status line, Scuttle wraps it instead of replacing it.
- It works in the CLI. **Whether the desktop app's Code tab runs status lines is unverified.** We test it in V2, and if it doesn't, the transcript numbers are used instead.

### 3d. Multiple sessions
Each session is tracked separately. The HUD shows the **most recently active** session, and lists the others so you can click one. While the card is open it stays on the session you were reading. A waiting or error state in *any* session takes priority for the crab's animation.

---

## 4. Approvals from the HUD (V3)

- Scuttle registers a `PermissionRequest` **HTTP hook**. When Claude Code wants to run a tool, the request comes to Scuttle, the crab goes into alert, and the card auto-peeks (if enabled) showing the **tool name and the full command or file path**.
- Buttons:
  - **Allow** → replies with `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`
  - **Deny** → same, with `"behavior":"deny"`
  - **Answer in Claude** → replies with no decision, so Claude Code shows its normal prompt
- **Safety rules:**
  - Scuttle never auto-allows anything.
  - Timeout (default 60 s, configurable) falls back to Claude's normal prompt.
  - The server listens only on `127.0.0.1` and rejects browser-origin requests (checks the `Origin` header).
  - Approval is off until you turn it on in settings.
- **To verify in V3:** whether the desktop app's Code tab honours `PermissionRequest` hooks the same way as the CLI.
- Questions from Claude (AskUserQuestion) are shown read-only with an **"Open Claude"** button. Answering them from the HUD is a stretch goal.

---

## 5. Folder structure

```
scuttle/
├─ README.md            ← GIF demo, install, unofficial notice, credits
├─ PLAN.md
├─ LICENSE              ← MIT
├─ package.json / vite.config.ts / tsconfig.json
├─ src/                 ← React UI
│  ├─ main.tsx, App.tsx
│  ├─ components/  Crab.tsx, HudCard.tsx, ContextBar.tsx,
│  │               ApprovalCard.tsx, DebugPanel.tsx
│  ├─ mascot/      crabSprite.ts (built-in crab), Mascot.tsx (crab / GIF / sprite-sheet renderer)
│  ├─ state/       store.ts (Zustand), types.ts
│  └─ styles/      hud.css
├─ src-tauri/           ← Rust
│  ├─ tauri.conf.json, Cargo.toml, icons/
│  └─ src/
│     ├─ main.rs, lib.rs
│     ├─ win_position.rs   taskbar / work-area / DPI / snapping
│     ├─ tray.rs
│     ├─ mascots.rs      mascot packs + .zip import
│     ├─ hook_server.rs    local HTTP server (axum)
│     ├─ hooks_install.rs  connect/disconnect settings.json safely
│     ├─ transcript.rs     .jsonl tailing + parsing
│     ├─ status_tap.rs
│     ├─ state.rs          session state machine
│     └─ approvals.rs
├─ tests/fixtures/      ← sample hook payloads + transcript snippets
└─ .github/workflows/   ← build.yml (CI), release.yml (tauri-action → .exe/.msi)
```

---

## 6. The crab (sprite plan)

- **Size:** 26×26 art pixels. Each one covers a whole number of screen pixels at every DPI, so it stays crisp.
- **Palette:** our own (coral shell, dark outline, pink cheeks). No glows: moods read from the pose alone.

| State | Animation |
|---|---|
| Idle | breathes, blinks, watches the mouse; now and then waves, snips, dances, blows a bubble, stretches or dozes off |
| Thinking | claw to chin, a thought cloud that ends in a light bulb |
| Working | strolls along the taskbar humming, and types on a tiny laptop when it stops |
| Waiting | hops and waves both claws under a "!" speech bubble |
| Done | jumps in a party hat with pixel confetti |
| Error | bumped its head: sits swaying with a plaster on, eyes squeezed shut, seeing stars |
| Sleeping | yawns, gets pillow, quilt and nightcap, then naps: the quilt rises with each breath, "z z z", a snore bubble, a foot poking out |

Sprites start as code-generated pixel grids, so they're easy to tweak and the sources live in the repo.

### 6b. Mascot packs (bring your own animated character)
The crab ships built in. Users can import their own animated characters (a walking dog, a robot, a sprite pack) and switch between them without recompiling. Full guide: `docs/MASCOT_PACKS.md`.

- **Storage:** `%APPDATA%\Scuttle\mascots\<pack>\`. Scuttle's config lives next to it in `%APPDATA%\Scuttle\config.json`.
- **Files:** `idle`, `walk` (used for thinking and working), `waiting`, `done`, `error`, as animated GIF, animated WebP, PNG/JPEG, or horizontal PNG sprite sheets (`sheet.png` or per-state sheets, with frames/fps set in an optional `mascot.json`).
- **Fallbacks:** a missing state uses `idle`; a missing `idle` uses `walk`. One image is a complete pack.
- **Walking + auto-flip:** while Claude works, the mascot strolls left along the taskbar and back. With `autoFlip: true` (the default) the walk art is mirrored (`scaleX(-1)`) when heading left, based on the pack's `facing`.
- **Tray → Mascots:** the installed list with a checkmark on the active one, **Import Mascot (.zip)...**, and **Open Mascots Folder**. Folders dropped in by hand appear automatically.
- **Import safety:** blocks zip-slip paths and caps size (10 MB/file, 60 MB total, 200 entries). Only images, `mascot.json` and text notes are extracted. The pack must have an `idle` or `walk` asset. Name clashes become `name-2`.
- **Rendering:** the Tauri asset protocol is scoped to `$DATA/Scuttle/mascots/**` (that's `%APPDATA%\Scuttle\mascots`). The UI loads files straight from disk with `convertFileSrc()`.
- The repo only ships our original crab (plus `examples/pixel-crab-pack`). Users are responsible for the rights to art they import.

---

## 7. Roadmap

### Phase 0: Setup (done by me, on your PC, after you approve)
- Check for and install what's missing:
  - Node.js LTS
  - Rust (rustup, MSVC toolchain)
  - Visual Studio 2022 Build Tools (C++ workload)
  - WebView2 (already on Windows 10/11)
  - Git
- Create the project folder (e.g. `C:\Users\<you>\Projects\scuttle`), `git init`, and the first commit.
- Create the GitHub repo **with you** (you'll sign in to GitHub yourself).

### V1: Crab + card, fake data
- Transparent, topmost, hidden-from-Alt+Tab window perched above the taskbar (all edges, DPI-correct).
- Drag + edge snapping + saved position.
- Tray icon with the full menu.
- All 7 crab animations.
- Expanding dark HUD card with fake values (model · effort, context bar, written tokens, a fake approval).
- **Debug panel** with a button per state.
- **Mascot packs:** .zip import, tray switcher, fallbacks, auto-flip while walking, example pack.

**Done when:** the crab sits correctly at 100% and 150% scaling, every debug button plays the right animation, and the card opens and closes smoothly.

### V2: Live data
- Hook server + Connect/Disconnect.
- Event → state mapping.
- Transcript tailing for tokens and model.
- Optional status-line tap.
- Multi-session handling.
- Unit tests on fixtures.
- Real-world check with **both** the CLI and the desktop Code tab, with findings documented in the README.

**Done when:** running a real Claude Code task makes the crab go Thinking → Working → Done on its own, and the numbers match Claude Code's `/context` within a few %.

### V3: Approvals + release
- PermissionRequest flow with Allow/Deny/Answer in Claude, auto-peek, timeout fallback.
- Settings screen and "Start with Windows".
- App icon.
- GitHub Actions release producing a **portable `.exe`** (plus an optional `.msi`).
- README with a demo GIF.

**Done when:** an approval clicked in the HUD actually lets the command run, and a fresh Windows PC can download the `.exe` and run it with no setup.

---

## 8. Risks and unknowns

| Risk | Plan |
|---|---|
| Transcript format changes in a Claude Code update | Defensive parser + fixtures. Hooks and the status tap are the documented sources and take priority |
| Desktop Code tab may not run status-line commands or permission hooks | Tested in V2/V3. Transcript fallback for numbers, "Answer in Claude" fallback for approvals |
| Windows SmartScreen warns on an unsigned `.exe` | Documented in the README. Code signing is a later, optional step |
| Taskbar quirks (Windows 11 centered taskbar, multiple monitors, auto-hide) | The perch logic uses the tray side, not the taskbar centre, and is tested on each case |
