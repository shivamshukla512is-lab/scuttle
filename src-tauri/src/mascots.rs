//! Custom mascot packs: bring your own animated character, no recompiling.
//!
//! Packs live in `%APPDATA%\Scuttle\mascots\<pack>\`. A pack is a folder of files named after states:
//!
//! ```text
//! idle.gif     walk.webp     waiting.png     done.gif     error.png     mascot.json (optional)
//! ```
//!
//! Supported: animated GIF, animated WebP, static PNG/JPEG, and horizontal PNG sprite sheets.
//! A missing state falls back to `idle` (and `idle` falls back to `walk`), so incomplete packs still work.
//!
//! Optional `mascot.json`:
//! ```json
//! {
//!   "name": "Golden Retriever",
//!   "autoFlip": true,          // mirror the walk animation when walking left
//!   "facing": "right",         // which way the art faces
//!   "pixelated": false,        // crisp scaling for pixel art
//!   "sheet": { "frames": 8, "fps": 10 },            // sheet.png used for any state without its own file
//!   "states": {
//!     "walk": { "file": "walk.png", "frames": 6, "fps": 12 },   // a horizontal sprite sheet
//!     "done": "party.gif"                                         // or just a file name
//!   }
//! }
//! ```

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const BUILTIN_ID: &str = "crab";
pub const STATES: [&str; 5] = ["idle", "walk", "waiting", "done", "error"];
const EXTS: [&str; 5] = ["gif", "webp", "png", "jpg", "jpeg"];
const MAX_FILE: u64 = 10 * 1024 * 1024;
const MAX_ZIP_TOTAL: u64 = 60 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 200;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(untagged)]
enum StateSpec {
    #[default]
    None,
    File(String),
    Sheet {
        file: String,
        #[serde(default)]
        frames: Option<u32>,
        #[serde(default)]
        fps: Option<f64>,
    },
}

#[derive(Debug, Clone, Deserialize)]
struct SheetSpec {
    frames: u32,
    #[serde(default)]
    fps: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Manifest {
    name: Option<String>,
    auto_flip: Option<bool>,
    facing: Option<String>,
    pixelated: Option<bool>,
    sheet: Option<SheetSpec>,
    states: BTreeMap<String, StateSpec>,
}

/// One state's animation, ready for the UI.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StateAsset {
    /// Absolute path on disk; the UI turns it into an asset:// URL with convertFileSrc().
    pub path: String,
    /// Set for horizontal sprite sheets; `None` means a plain (possibly animated) image.
    pub frames: Option<u32>,
    pub fps: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MascotPack {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub auto_flip: bool,
    pub facing: String,
    pub pixelated: bool,
    /// Always has all five states after fallbacks are applied (empty for the built-in crab).
    pub states: BTreeMap<String, StateAsset>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MascotMeta {
    pub id: String,
    pub name: String,
}

fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

fn check_image(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|_| format!("missing file {}", file_name(path)))?;
    if meta.len() > MAX_FILE {
        return Err(format!("{} is larger than 10 MB", file_name(path)));
    }
    let mut head = [0u8; 16];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).map_err(|e| e.to_string())?;
    if !is_image(&head[..n]) {
        return Err(format!("{} isn't a GIF, WebP, PNG or JPEG image", file_name(path)));
    }
    Ok(())
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Only plain file names inside the pack folder (no `..`, no sub-paths).
fn safe_name(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.contains("..") {
        return Err(format!("\"{name}\" must be a plain file name inside the pack"));
    }
    Ok(name)
}

/// Find `<state>.<ext>` by convention (case-insensitive).
fn find_by_convention(dir: &Path, state: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
            let ext = p.extension().map(|s| s.to_string_lossy().to_lowercase());
            stem.as_deref() == Some(state) && ext.map(|e| EXTS.contains(&e.as_str())).unwrap_or(false)
        })
        .collect();
    found.sort_by_key(|p| EXTS.iter().position(|e| p.extension().unwrap().to_string_lossy().eq_ignore_ascii_case(e)));
    found.into_iter().next()
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    match std::fs::read_to_string(dir.join("mascot.json")) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("mascot.json: {e}")),
        Err(_) => Ok(Manifest::default()),
    }
}

fn pretty_name(id: &str) -> String {
    id.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Read and validate a pack folder, applying fallbacks.
pub fn load_dir(dir: &Path, id: &str) -> Result<MascotPack, String> {
    let m = read_manifest(dir)?;
    for key in m.states.keys() {
        if !STATES.contains(&key.as_str()) {
            return Err(format!("unknown state \"{key}\" in mascot.json (use: {})", STATES.join(", ")));
        }
    }

    let mut found: BTreeMap<String, StateAsset> = BTreeMap::new();
    for state in STATES {
        let asset = match m.states.get(state) {
            Some(StateSpec::File(f)) => Some((dir.join(safe_name(f)?), None, None)),
            Some(StateSpec::Sheet { file, frames, fps }) => Some((dir.join(safe_name(file)?), *frames, *fps)),
            _ => find_by_convention(dir, state).map(|p| (p, None, None)),
        };
        if let Some((path, frames, fps)) = asset {
            check_image(&path)?;
            if frames == Some(0) {
                return Err(format!("\"{state}\" has frames: 0"));
            }
            found.insert(state.into(), StateAsset { path: path.to_string_lossy().into(), frames, fps: fps.or(Some(8.0)).filter(|_| frames.is_some()) });
        }
    }

    // sheet.png: a shared horizontal sprite sheet for any state without its own file
    let sheet = dir.join("sheet.png");
    let sheet_asset = if sheet.exists() {
        check_image(&sheet)?;
        let spec = m.sheet.clone().ok_or("sheet.png needs \"sheet\": { \"frames\": N } in mascot.json")?;
        if spec.frames == 0 {
            return Err("sheet frames must be at least 1".into());
        }
        Some(StateAsset { path: sheet.to_string_lossy().into(), frames: Some(spec.frames), fps: Some(spec.fps.unwrap_or(8.0)) })
    } else {
        None
    };

    let base = found
        .get("idle")
        .or_else(|| found.get("walk"))
        .cloned()
        .or(sheet_asset.clone())
        .ok_or("a mascot pack needs at least an idle or walk image (e.g. idle.gif or walk.png)")?;

    let mut states = BTreeMap::new();
    for state in STATES {
        let a = found.get(state).cloned().or(sheet_asset.clone()).unwrap_or(base.clone());
        states.insert(state.to_string(), a);
    }
    // If only "walk" was supplied, idle uses it too (already handled by `base`).

    Ok(MascotPack {
        id: id.into(),
        name: m.name.unwrap_or_else(|| pretty_name(id)),
        builtin: false,
        auto_flip: m.auto_flip.unwrap_or(true),
        facing: match m.facing.as_deref() {
            Some("left") => "left".into(),
            _ => "right".into(),
        },
        pixelated: m.pixelated.unwrap_or(false),
        states,
    })
}

pub fn builtin() -> MascotPack {
    MascotPack {
        id: BUILTIN_ID.into(),
        name: "Scuttle the crab".into(),
        builtin: true,
        auto_flip: false,
        facing: "right".into(),
        pixelated: true,
        states: BTreeMap::new(),
    }
}

pub fn load(root: &Path, id: &str) -> Result<MascotPack, String> {
    if id == BUILTIN_ID {
        return Ok(builtin());
    }
    safe_name(id)?;
    load_dir(&root.join(id), id)
}

/// Built-in crab first, then every valid pack folder (broken packs are skipped).
pub fn list(root: &Path) -> Vec<MascotMeta> {
    let mut out = vec![MascotMeta { id: BUILTIN_ID.into(), name: "Scuttle the crab".into() }];
    let mut found: Vec<MascotMeta> = std::fs::read_dir(root)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| {
                    let id = e.file_name().to_string_lossy().to_string();
                    if id.starts_with('.') || id == BUILTIN_ID {
                        return None;
                    }
                    load_dir(&e.path(), &id).ok().map(|p| MascotMeta { id, name: p.name })
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.extend(found);
    out
}

fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() || s == BUILTIN_ID { "mascot".into() } else { s }
}

/// Ask for a .zip, install it and switch to it.
pub fn pick_and_import(app: AppHandle) {
    std::thread::spawn(move || {
        let picked = app
            .dialog()
            .file()
            .set_title("Import a character")
            .add_filter("Mascot pack (.zip)", &["zip"])
            .blocking_pick_file();
        let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
            return;
        };
        let dir = app.state::<crate::AppState>().mascots_dir.clone();
        let done = import_zip(&dir, &path).and_then(|id| crate::change_setting(&app, "activeMascot", id.into()));
        if let Err(e) = done {
            app.dialog()
                .message(format!("Couldn't import that one:\n{e}"))
                .title("Scuttle")
                .kind(MessageDialogKind::Error)
                .show(|_| {});
        }
    });
}

/// Extract a .zip into the mascots folder, validate it, and return the new pack's id.
/// Guards against zip-slip paths, zip bombs and non-image files.
pub fn import_zip(root: &Path, zip_path: &Path) -> Result<String, String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "that file isn't a valid .zip".to_string())?;
    if zip.len() > MAX_ZIP_ENTRIES {
        return Err(format!("the zip has more than {MAX_ZIP_ENTRIES} files"));
    }

    // If every file sits inside one top-level folder (ignoring macOS junk), strip that folder.
    let first = |p: &PathBuf| p.components().next().map(|c| c.as_os_str().to_owned());
    let names: Vec<PathBuf> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().filter(|f| !f.is_dir()).and_then(|f| f.enclosed_name()))
        .filter(|p| first(p).map(|c| c != "__MACOSX").unwrap_or(false))
        .collect();
    let prefix = names.first().and_then(first).filter(|top| {
        names.iter().all(|n| first(n).as_ref() == Some(top) && n.components().count() >= 2)
    });

    let tmp = root.join(format!(".importing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let result = (|| -> Result<String, String> {
        let mut total = 0u64;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let Some(path) = entry.enclosed_name() else {
                return Err("the zip contains an unsafe path".into());
            };
            let rel = match &prefix {
                Some(p) => path.strip_prefix(p).unwrap_or(&path).to_path_buf(),
                None => path,
            };
            // Packs are flat: ignore anything in sub-folders (e.g. __MACOSX) and hidden files
            if rel.components().count() != 1 {
                continue;
            }
            let name = file_name(&rel);
            if name.starts_with('.') {
                continue;
            }
            let ext = rel.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !EXTS.contains(&ext.as_str()) && !matches!(ext.as_str(), "json" | "txt" | "md") {
                continue;
            }
            if entry.size() > MAX_FILE {
                return Err(format!("{name} is larger than 10 MB"));
            }
            total += entry.size();
            if total > MAX_ZIP_TOTAL {
                return Err("the zip is larger than 60 MB once extracted".into());
            }
            let mut out = std::fs::File::create(tmp.join(&name)).map_err(|e| e.to_string())?;
            // `take` caps the bytes actually written, in case the header lies about the size
            std::io::copy(&mut (&mut entry).take(MAX_FILE + 1), &mut out).map_err(|e| e.to_string())?;
        }

        let stem = zip_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let pack = load_dir(&tmp, &stem)?;
        let base = slug(&pack.name);
        let mut id = base.clone();
        let mut n = 2;
        while root.join(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        std::fs::rename(&tmp, root.join(&id)).map_err(|e| e.to_string())?;
        Ok(id)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000";
    const GIF: &[u8] = b"GIF89a0000000000";

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scuttle-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_states_fall_back_to_idle() {
        let d = tmpdir("fallback");
        std::fs::write(d.join("idle.gif"), GIF).unwrap();
        std::fs::write(d.join("Walk.WEBP"), b"RIFF0000WEBP0000").unwrap();
        let p = load_dir(&d, "golden-retriever").unwrap();
        assert_eq!(p.name, "Golden Retriever");
        assert!(p.states["walk"].path.ends_with("Walk.WEBP"));
        assert_eq!(p.states["done"], p.states["idle"]);
        assert_eq!(p.states["error"], p.states["idle"]);
    }

    #[test]
    fn walk_only_pack_is_valid() {
        let d = tmpdir("walkonly");
        std::fs::write(d.join("walk.png"), PNG).unwrap();
        let p = load_dir(&d, "bot").unwrap();
        assert_eq!(p.states["idle"], p.states["walk"]);
    }

    #[test]
    fn sheet_and_manifest() {
        let d = tmpdir("sheet");
        std::fs::write(d.join("sheet.png"), PNG).unwrap();
        std::fs::write(d.join("run.png"), PNG).unwrap();
        std::fs::write(
            d.join("mascot.json"),
            r#"{"name":"Robo","autoFlip":false,"sheet":{"frames":4,"fps":6},
               "states":{"walk":{"file":"run.png","frames":6,"fps":12}}}"#,
        )
        .unwrap();
        let p = load_dir(&d, "robo").unwrap();
        assert!(!p.auto_flip);
        assert_eq!(p.states["walk"].frames, Some(6));
        assert_eq!(p.states["idle"].frames, Some(4));
        assert_eq!(p.states["idle"].fps, Some(6.0));
    }

    #[test]
    fn rejects_empty_and_bad_packs() {
        let d = tmpdir("empty");
        assert!(load_dir(&d, "x").is_err());
        std::fs::write(d.join("idle.png"), b"not an image").unwrap();
        assert!(load_dir(&d, "x").is_err());
        std::fs::write(d.join("idle.png"), PNG).unwrap();
        std::fs::write(d.join("mascot.json"), r#"{"states":{"idle":"../../secret.png"}}"#).unwrap();
        assert!(load_dir(&d, "x").is_err());
    }

    fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn imports_zip_with_top_folder() {
        let root = tmpdir("ziproot");
        let zp = std::env::temp_dir().join(format!("pack-{}.zip", std::process::id()));
        make_zip(
            &zp,
            &[
                ("Doggo/idle.gif", GIF),
                ("Doggo/walk.gif", GIF),
                ("Doggo/mascot.json", br#"{"name":"Golden Retriever"}"#),
                ("Doggo/evil.exe", b"MZ"),
                ("__MACOSX/Doggo/._idle.gif", b"junk"),
            ],
        );
        let id = import_zip(&root, &zp).unwrap();
        assert_eq!(id, "golden-retriever");
        assert!(root.join(&id).join("walk.gif").exists());
        assert!(!root.join(&id).join("evil.exe").exists());
        assert_eq!(list(&root).len(), 2);
        // Importing again gets a new id instead of overwriting
        assert_eq!(import_zip(&root, &zp).unwrap(), "golden-retriever-2");
    }

    #[test]
    fn rejects_zip_without_idle_or_walk() {
        let root = tmpdir("zipbad");
        let zp = std::env::temp_dir().join(format!("bad-{}.zip", std::process::id()));
        make_zip(&zp, &[("done.gif", GIF), ("readme.txt", b"hi")]);
        assert!(import_zip(&root, &zp).is_err());
        assert_eq!(list(&root).len(), 1, "nothing left behind");
    }

    #[test]
    fn bundled_example_pack_loads() {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/pixel-crab-pack");
        let p = load_dir(&d, "pixel-crab-pack").unwrap();
        assert_eq!(p.name, "Pixel Crab (example pack)");
        assert_eq!(p.states["walk"].frames, Some(6));
        assert_eq!(p.states["idle"].frames, Some(12));
    }
}
