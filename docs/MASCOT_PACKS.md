# Mascot packs

You can swap the crab for any animated character you like, such as a walking dog, a robot or your own pixel art. You don't need to write or build any code.

## Install a pack

1. Click the crab, then the gear, then **Import a character**.
2. Pick the `.zip`. Scuttle checks it, installs it and switches to it.

You can also drop a pack **folder** straight into `%APPDATA%\Scuttle\mascots\`. It shows up the next time you open the settings. **Open their folder** takes you there.

Switch back to the crab at any time in the settings.

## Make a pack

A pack is a folder (or a `.zip` of one) with an image per state:

| File | Shown when Claude is… |
|---|---|
| `idle.*` | idle or asleep |
| `walk.*` | thinking or working (the mascot strolls along the taskbar) |
| `waiting.*` | waiting for your permission or answer |
| `done.*` | finished a task |
| `error.*` | hit an error |

- **Formats:** animated GIF, animated WebP, PNG, JPEG, or a **horizontal PNG sprite sheet** (frames side by side, all the same width).
- **Only one file is required:** `idle` *or* `walk`. Any missing state falls back to `idle`, so a single GIF is a complete pack.
- **Throwing:** there's nothing to draw. Scuttle spins your art in the air and squashes it against the side of the screen.
- **Size:** the art is scaled to fit the mascot box (about 64 × 46 px), so small and square-ish works best. Max 10 MB per file.
- **Walking direction:** draw your walk facing right. With `autoFlip` on (the default), Scuttle mirrors it when walking left.

### Optional `mascot.json`

```json
{
  "name": "Golden Retriever",
  "autoFlip": true,
  "facing": "right",
  "pixelated": false,
  "sheet": { "frames": 8, "fps": 10 },
  "states": {
    "walk": { "file": "run.png", "frames": 6, "fps": 12 },
    "done": "party.gif"
  }
}
```

| Key | Meaning | Default |
|---|---|---|
| `name` | Name shown in the settings | folder name |
| `autoFlip` | Mirror the walk animation when walking left | `true` |
| `facing` | Which way your art faces: `"right"` or `"left"` | `"right"` |
| `pixelated` | Crisp scaling for pixel art | `false` |
| `sheet` | If you include `sheet.png`, how many frames it has and its fps. It's used for any state without its own file | none |
| `states` | Point a state at a different file name. Use `{ "file", "frames", "fps" }` for a sprite sheet | `<state>.<ext>` |

A full working example lives in [`examples/pixel-crab-pack`](../examples/pixel-crab-pack): sprite sheets plus a `mascot.json`.

## What the importer allows

- Only image files (`gif`, `webp`, `png`, `jpg`), `mascot.json`, and `.txt`/`.md` notes are extracted. Everything else is ignored.
- Files must sit at the top of the pack (one wrapping folder is fine). Sub-folders like `__MACOSX` are skipped.
- Unsafe paths, files over 10 MB and zips over 60 MB extracted are rejected.
- Importing a pack with the same name never overwrites. It's installed as `name-2`.

## About using other people's characters

Scuttle ships only its own original crab. If you import art you didn't make (a game character, a company mascot), that's between you and the owner. Please don't publish packs of characters you don't have the rights to share.
