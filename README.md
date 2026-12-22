#  Scuttle

**A tiny pixel crab that lives on your Windows taskbar and shows what Claude Code is doing.**

Scuttle sits just left of your system tray. It breathes while Claude is idle, scuttles along the taskbar while it works, waves its claws when Claude needs your permission, and celebrates when a task is done. Click it for a dark HUD card with the model, context usage and token stats.

> ⚠️ **Unofficial.** Scuttle is a fan project and is not affiliated with or endorsed by Anthropic.
> Inspired by the Claude Code status displays people have built for the MacBook Touch Bar.

<p align="center"><img src="docs/demo.gif" alt="Scuttle asleep on the taskbar under a quilt. It wakes up and gets to work, the card shows a Claude Code permission request, Allow is clicked, and the crab celebrates when the task is done" width="480"></p>

## Moods

Scuttle acts out what Claude Code is doing: idle, thinking, working, waiting for you, done, error and asleep. When nothing is happening he waves, blows bubbles, dances, or watches your mouse go by, and he likes being petted (just hover). When things go quiet he yawns, tucks himself in under a patchwork quilt, and naps. You can also drag him anywhere; he snaps to screen edges and back onto the taskbar.

<p align="center"><img src="docs/moods.gif" alt="Twelve little scenes: idle, thinking, typing on a tiny laptop, strolling, waiting for you, done in a party hat, seeing stars after an error, asleep under a quilt, petted, waving, dancing and blowing bubbles" width="480"></p>

## Status

| Phase | What | Status |
|---|---|---|
| **V1** | Taskbar-perched crab, 7 animations, drag + snap, HUD card, tray menu, custom mascot packs, debug buttons | ✅ runs on Windows |
| **V2** | Live status from Claude Code hooks, model/context/tokens from session logs, plan usage left from the status line | ✅ works |
| **V3** | Allow/Deny permission prompts from the card, Start with Windows, installer + GitHub release workflow | ✅ built, testing |

See [PLAN.md](PLAN.md) for the full design.

## Features (V1)

- **Lives on the taskbar.** Auto-detects your monitor's work area, taskbar edge and DPI scaling (100%–200%, mixed monitors).
- **Out of the way.** It's not in the taskbar or Alt+Tab, stays on top, and ducks out of sight when a game or video goes fullscreen on its own monitor.
- **Drag it anywhere.** It snaps to screen edges and back onto the taskbar, and remembers where you left it.
- **Seven moods:** idle, thinking, working, waiting for you, done, error, asleep.
- **HUD card:** model and effort, context bar, tokens written, and **usage left** (5-hour and weekly). Usage needs a Pro/Max plan and Claude Code running in a terminal. The desktop app doesn't share it yet.
- **Allow / Deny from the card.** When Claude Code asks permission, the card pops up showing the exact command. Scuttle holds the request for 30 seconds. If you don't click, Claude Code asks you itself as usual. Nothing is ever auto-approved, and you can turn this off in the tray.
- **Limit forecast.** The card says when you'll hit your 5-hour or weekly limit at your recent pace, and pops up once when that's close (45 minutes for the 5-hour limit, a day for the weekly one). It's an estimate, and needs the same terminal setup as usage.
- **Up next.** While Claude is working, type its next task on the card. When Claude finishes, Scuttle hands it over, in the same session and with the same permissions. Line up to five, or remove them before they start.
- **Connect to Claude Code** with one click. Scuttle adds its hooks to `~/.claude/settings.json` while it's running and removes them when it quits. It never touches your other settings, and keeps a backup (`settings.json.scuttle-backup`).
- **Mascot packs:** import your own animated character from a `.zip` (GIF, WebP, PNG or sprite sheets). See [docs/MASCOT_PACKS.md](docs/MASCOT_PACKS.md).
- **Tray menu:** Hide/Show, Reset position, Connected to Claude Code, Allow/Deny from Scuttle, Start with Windows, Auto-peek, Mascots, Debug buttons, Quit.

## Install

Download the latest **`Scuttle_x.y.z_x64-setup.exe`** from [Releases](../../releases) and run it. No admin needed. Prefer not to install? Grab **`Scuttle-portable.exe`** instead.

Then right-click the crab in your system tray → **Connected to Claude Code**.

> Windows may say "Windows protected your PC" because Scuttle isn't code-signed (that costs money). Click **More info → Run anyway**. The full source is here, so you can check it or build it yourself.

## Build it yourself

You need Windows 10/11 with:
- [Node.js LTS](https://nodejs.org)
- [Rust](https://rustup.rs)
- Visual Studio 2022 Build Tools with the **Desktop development with C++** workload

Quick install with winget:

```powershell
winget install -e --id OpenJS.NodeJS.LTS
winget install -e --id Rustlang.Rustup
winget install -e --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

Then:

```powershell
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # make the installer + exe in src-tauri/target/release
```

The first Rust build takes a few minutes. After that it's fast.

## How it works

- **Frontend:** React + TypeScript (Vite), drawn in a transparent, frameless WebView2 window.
- **Backend:** Rust (Tauri v2):
  - [`geometry.rs`](src-tauri/src/geometry.rs): perch, snap and card-layout math (unit tested)
  - [`platform.rs`](src-tauri/src/platform.rs): Win32 calls for the taskbar, monitors, DPI, tool-window style, clickable shape, topmost and fullscreen detection
  - [`motion.rs`](src-tauri/src/motion.rs): strolling, falling and gliding (unit tested)
  - [`live.rs`](src-tauri/src/live.rs): local server for Claude Code's hooks, permission requests and the up-next list (unit tested)
  - [`forecast.rs`](src-tauri/src/forecast.rs): limit forecast math (unit tested)
  - [`mascots.rs`](src-tauri/src/mascots.rs): mascot pack loading, fallbacks and safe `.zip` import (unit tested)
  - [`tray.rs`](src-tauri/src/tray.rs): system tray menu
- **The crab** is generated from code in [`crabSprite.ts`](src/mascot/crabSprite.ts). The parts are small pixel grids, and [`crabMoves.ts`](src/mascot/crabMoves.ts) has every move, so both are easy to tweak.

Run the Rust tests with `cargo test --lib` inside `src-tauri`.

## License

MIT. The pixel crab is original art made for this project.
