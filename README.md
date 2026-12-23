# Scuttle

A little pixel crab that lives on your Windows taskbar and shows you what Claude Code is up to.

<p align="center"><img src="docs/demo.gif" alt="Scuttle asleep on the taskbar under a quilt. It wakes up, Claude asks for permission on the card, Allow gets clicked, and the crab celebrates when the task is done" width="480"></p>

When Claude is working, the crab wanders along the taskbar or types on a tiny laptop. When Claude needs you, it throws its claws up and opens a card so you can answer right there. When Claude finishes, it puts on a party hat. That way you can go do something else and still notice when it's your turn.

Scuttle is a fan project. It isn't made or endorsed by Anthropic. The idea came from the Claude Code status displays people have built for the MacBook Touch Bar.

## Moods

<p align="center"><img src="docs/moods.gif" alt="Twelve little scenes: idle, thinking, typing on a tiny laptop, strolling, waiting for you, done in a party hat, seeing stars after an error, asleep under a quilt, petted, waving, dancing and blowing bubbles" width="480"></p>

If nothing's going on, he waves, blows bubbles, dances, or watches your mouse go past. Hover over him to pet him. You can also pick him up and put him somewhere else, and he'll remember the spot.

Swing him and let go, and he flies. He tumbles through the air, smacks into the side of your screen if you threw him hard enough, and needs a second to stop seeing stars. You can catch him on the way down, too.

<p align="center"><img src="docs/throw.gif" alt="The crab gets thrown across the screen, splats against the side, falls to the taskbar and sits there dizzy" width="480"></p>

Leave him alone for a while and he goes to bed.

<p align="center"><img src="docs/nap.gif" alt="The crab closes its eyes, naps under a patchwork quilt in a nightcap, then wakes up again" width="320"></p>

## What's on the card

Click the crab to open it.

<p align="center"><img src="docs/up-next.gif" alt="The card shows context, 5-hour and weekly usage and a warning about the 5-hour limit, while someone types a next task for Claude and adds it to the list" width="320"></p>

- **How full things are.** Context, tokens written, and how much of your 5-hour and weekly limits you've used.
- **When you'll run out.** At your recent pace, the card says roughly when you'll hit a limit, and pops up once when it's getting close. It's a guess, so don't plan your day around it.
- **Every Claude you have running.** If you've got a few going, the card lists them with what each one is doing. Click one to see its details.
- **Allow or Deny.** If Claude wants to run something, you see the whole command, however long, and can answer from the card. If several ask at once, you answer them one after another. After 30 seconds without a click, Claude Code asks you itself like it normally would. Scuttle never approves anything on its own.
- **Up next.** Type the next task while Claude is still busy, and Scuttle hands it over when the current one finishes. You can line up five.

### If you use the Claude desktop app

Sessions in the app's Code tab work like the ones in a terminal.

Regular chats work differently, because the app doesn't tell other programs about them. Scuttle uses Windows' accessibility features, the ones screen readers rely on, to check whether Claude's Stop button is showing. If it is, Claude is still replying. If Claude asks you a question or needs permission for something, the crab waves you over, but you answer in the app. It uses the names of buttons and boxes, plus the page's title and address so the card can say which chat it means. It doesn't use your conversation, and nothing leaves your computer. To turn it off, use **Follow the Claude desktop app** in the settings.

It should work in every language the Claude app comes in, though we've only tried English.

There are some limits. Scuttle can only see the chat you have open, so if you switch away mid-reply it won't know when that reply is done. It can't see a minimized window either. The crab keeps doing what it was doing for about two minutes, then rests, and it catches up when you bring the app back.

Up next doesn't work in regular chats, because Scuttle has no way to send a message there.

### Usage

Usage and limits need a Pro or Max plan, and Claude Code installed and signed in. They cover regular chats too. If you're not using Claude Code in a terminal, Scuttle asks it for the numbers every few minutes with its `/usage` command, which doesn't use up any of your limit.

## Install

Get `Scuttle_x.y.z_x64-setup.exe` from [Releases](../../releases) and run it. It doesn't need admin. If you'd rather not install anything, `Scuttle-portable.exe` works by itself.

Then click the crab and press **Connect**.

Windows will probably say it "protected your PC". That's because the app isn't code-signed, which costs money. Click **More info**, then **Run anyway**. Some antivirus apps don't like new unsigned programs either. Trend Micro, for example, blocked a fresh build of Scuttle until we clicked **Open File** in its popup. All the code is here if you want to read it first.

### Settings

Click the gear on the card, or right-click the crab in your system tray and pick **Settings**.

<p align="center"><img src="docs/settings.png" alt="The settings: crab size, walking, throwing, hiding during fullscreen videos, when to open the card, sounds, the Claude connections, colors and starting with Windows" width="360"></p>

You can make him bigger, keep him in one spot, turn off throwing, turn on a sound for when Claude needs you, stop the card from opening by itself, turn off Allow/Deny, or pick light or dark colors. Hiding him and quitting are in the tray menu.

### What connecting changes

Scuttle adds its hooks to `~/.claude/settings.json` while it's running and takes them out when you quit. It leaves your other settings alone and saves a backup next to the file, called `settings.json.scuttle-backup`.

## Use your own character

Don't want a crab? Import a `.zip` of GIFs, WebPs, PNGs or sprite sheets from the settings. One GIF is enough. [How to make a pack](docs/MASCOT_PACKS.md)

## Build it yourself

You need Windows 10 or 11, plus:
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

The first build takes a few minutes. After that it's quick.

## Poking around the code

The window is React and TypeScript, and everything that talks to Windows is Rust, using Tauri v2. Good places to start:

- [`crabSprite.ts`](src/mascot/crabSprite.ts) has the crab itself. He's drawn in code from small pixel grids, so you can change him with a text editor.
- [`crabMoves.ts`](src/mascot/crabMoves.ts) has all of his animations.
- [`motion.rs`](src-tauri/src/motion.rs) handles walking, falling, gliding and getting thrown.
- [`geometry.rs`](src-tauri/src/geometry.rs) works out where he stands and where the card goes.
- [`platform.rs`](src-tauri/src/platform.rs) has the Windows calls: monitors, scaling, fullscreen apps.
- [`SettingsCard.tsx`](src/components/SettingsCard.tsx) and [`config.rs`](src-tauri/src/config.rs) are the settings.
- [`live.rs`](src-tauri/src/live.rs) listens to Claude Code and handles permissions and Up next.
- [`desktop.rs`](src-tauri/src/desktop.rs) keeps an eye on the Claude desktop app.
- [`forecast.rs`](src-tauri/src/forecast.rs) does the limit math.

To run the Rust tests, use `cargo test --lib` inside `src-tauri`.

## License

MIT. The crab is original art made for this project.
