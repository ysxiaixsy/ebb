//! Presets: factory curves built into the plugin, and user presets saved as
//! JSON files in `%APPDATA%\Ebb\presets`.
//!
//! A preset sets the curve only, not Mix, Sync or Length. File I/O happens on
//! the GUI thread only, never on the audio thread.

use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::curve::{Curve, Point, SegMode};

/// One factory preset.
pub struct FactoryPreset {
    /// Name shown to the user.
    pub name: &'static str,
    /// The curve's points, already valid (see `Curve::normalize`).
    pub points: &'static [Point],
}

/// A point whose segment to the next point bends with `tension`.
const fn bent(x: f32, y: f32, tension: f32) -> Point {
    Point {
        x,
        y,
        tension,
        mode: SegMode::Curve,
    }
}

/// A point whose segment to the next point stays flat at `y`, then jumps.
const fn hold(x: f32, y: f32) -> Point {
    Point {
        x,
        y,
        tension: 0.0,
        mode: SegMode::Hold,
    }
}

/// Silent on the beat, then a curve back up to full volume by 60 % of the
/// cycle. Same sound as the curve the plugin used before presets existed.
const CLASSIC_PUMP: [Point; 3] = [
    bent(0.0, 0.0, 0.3),
    Point::new(0.6, 1.0),
    Point::new(1.0, 1.0),
];

/// Silent for the first quarter of the cycle, then a very quick rise back to
/// full volume.
const HARD_CUT: [Point; 4] = [
    hold(0.0, 0.0),
    Point::new(0.25, 0.0),
    Point::new(0.27, 1.0),
    Point::new(1.0, 1.0),
];

/// A gentle dip to 60 % on the beat that eases back to full volume over most of
/// the cycle.
const SOFT_SWELL: [Point; 3] = [
    bent(0.0, 0.6, 0.2),
    Point::new(0.75, 1.0),
    Point::new(1.0, 1.0),
];

/// Silent on the beat, then a long, slow rise that only reaches full volume
/// near the end of the cycle.
const LONG_BREATH: [Point; 3] = [
    bent(0.0, 0.0, 0.15),
    Point::new(0.9, 1.0),
    Point::new(1.0, 1.0),
];

/// Full volume for the first half of the cycle, silent for the second half.
const GATE: [Point; 3] = [hold(0.0, 1.0), hold(0.5, 0.0), Point::new(1.0, 0.0)];

/// Two Classic Pumps squeezed into one cycle: a dip on the beat and another
/// halfway through.
const DOUBLE_PUMP: [Point; 5] = [
    bent(0.0, 0.0, 0.3),
    hold(0.3, 1.0),
    bent(0.5, 0.0, 0.3),
    Point::new(0.8, 1.0),
    Point::new(1.0, 1.0),
];

/// Starts quiet and swells up faster and faster to full volume right at the
/// end of the cycle, then drops on the next beat, like a reversed sound.
const REVERSE: [Point; 2] = [bent(0.0, 0.0, 0.6), Point::new(1.0, 1.0)];

/// Full volume everywhere: no ducking.
const FLAT: [Point; 2] = [Point::new(0.0, 1.0), Point::new(1.0, 1.0)];

/// All factory presets, in the order they appear in the list.
pub const FACTORY_PRESETS: &[FactoryPreset] = &[
    FactoryPreset {
        name: "Classic Pump",
        points: &CLASSIC_PUMP,
    },
    FactoryPreset {
        name: "Hard Cut",
        points: &HARD_CUT,
    },
    FactoryPreset {
        name: "Soft Swell",
        points: &SOFT_SWELL,
    },
    FactoryPreset {
        name: "Long Breath",
        points: &LONG_BREATH,
    },
    FactoryPreset {
        name: "Gate",
        points: &GATE,
    },
    FactoryPreset {
        name: "Double Pump",
        points: &DOUBLE_PUMP,
    },
    FactoryPreset {
        name: "Reverse",
        points: &REVERSE,
    },
    FactoryPreset {
        name: "Flat",
        points: &FLAT,
    },
];

impl FactoryPreset {
    /// The preset as an editable curve.
    pub fn curve(&self) -> Curve {
        Curve::from_points(self.points)
    }
}

/// File name ending of user presets.
pub const USER_PRESET_EXTENSION: &str = ".ebb.json";

/// The format number written into user preset files.
pub const USER_PRESET_FORMAT: u32 = 1;

/// A user preset found on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPreset {
    /// The name stored in the file (shown in the menu).
    pub name: String,
    /// Where the file is.
    pub path: PathBuf,
}

/// Why a user preset could not be read or written.
#[derive(Debug)]
pub enum PresetError {
    /// The file or folder could not be read or written.
    Io(std::io::Error),
    /// The file is not a valid preset (bad JSON, unknown format number,
    /// empty name).
    Format(String),
}

impl fmt::Display for PresetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PresetError::Io(error) => {
                write!(f, "could not read or write the preset file: {error}")
            }
            PresetError::Format(reason) => write!(f, "not a valid Ebb preset: {reason}"),
        }
    }
}

impl From<std::io::Error> for PresetError {
    fn from(error: std::io::Error) -> Self {
        PresetError::Io(error)
    }
}

/// The folder for user presets: `%APPDATA%\Ebb\presets`. `None` if the
/// system has no such folder. Does not create it.
pub fn user_presets_dir() -> Option<PathBuf> {
    // On Windows `config_dir` is the roaming AppData folder (%APPDATA%).
    dirs::config_dir().map(|dir| dir.join("Ebb").join("presets"))
}

/// Every user preset in `dir`: the files ending in [`USER_PRESET_EXTENSION`],
/// sorted by name (ignoring case). A missing folder gives an empty list, and
/// files that cannot be read are skipped.
pub fn list_user_presets(dir: &Path) -> Vec<UserPreset> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut presets: Vec<UserPreset> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| has_preset_extension(path))
        .filter_map(|path| {
            let (name, _) = load_user_preset(&path).ok()?;
            Some(UserPreset { name, path })
        })
        .collect();
    presets.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    presets
}

/// Reads a user preset file and returns its name and curve. The curve comes
/// back normalized, so a hand-edited file still gives a valid curve.
pub fn load_user_preset(path: &Path) -> Result<(String, Curve), PresetError> {
    let text = fs::read_to_string(path)?;

    // Check the format number first, so a file from a newer Ebb says so
    // instead of failing on fields this version does not know.
    let header: PresetHeader =
        serde_json::from_str(&text).map_err(|e| PresetError::Format(e.to_string()))?;
    if header.format != USER_PRESET_FORMAT {
        return Err(PresetError::Format(format!(
            "unknown format number {} (expected {USER_PRESET_FORMAT})",
            header.format
        )));
    }

    let file: PresetFile =
        serde_json::from_str(&text).map_err(|e| PresetError::Format(e.to_string()))?;
    let name = file.name.trim();
    if name.is_empty() {
        return Err(PresetError::Format("the preset has no name".to_string()));
    }
    Ok((name.to_string(), Curve::from_points(&file.points)))
}

/// Saves `curve` under `name` in `dir` (creating the folder if needed), as a
/// file named after `name` with characters that Windows does not allow in file
/// names replaced. A file with the same name is overwritten. Returns the
/// file's path.
pub fn save_user_preset(dir: &Path, name: &str, curve: &Curve) -> Result<PathBuf, PresetError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(PresetError::Format("the preset has no name".to_string()));
    }

    let file = PresetFile {
        format: USER_PRESET_FORMAT,
        name: name.to_string(),
        points: curve.points.clone(),
    };
    let json =
        serde_json::to_string_pretty(&file).map_err(|e| PresetError::Format(e.to_string()))?;

    fs::create_dir_all(dir)?;
    let file_name = format!("{}{USER_PRESET_EXTENSION}", safe_file_stem(name));
    let path = dir.join(&file_name);

    // Write the whole file under a temporary name, then rename it over the
    // target, so a crash never leaves half a preset behind. The temporary
    // name does not end in the preset extension, so listing ignores it.
    let temp = dir.join(format!("{file_name}.{}.tmp", std::process::id()));
    let written = write_and_sync(&temp, json.as_bytes()).and_then(|()| fs::rename(&temp, &path));
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(path)
}

/// A user preset file as stored on disk.
#[derive(Serialize, Deserialize)]
struct PresetFile {
    format: u32,
    name: String,
    points: Vec<Point>,
}

/// Just the format number of a preset file, read before the rest.
#[derive(Deserialize)]
struct PresetHeader {
    format: u32,
}

/// Device names Windows reserves, whatever extension follows them.
const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Whether `path`'s file name ends in [`USER_PRESET_EXTENSION`], ignoring case.
fn has_preset_extension(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.to_lowercase()
                .ends_with(&USER_PRESET_EXTENSION.to_lowercase())
        })
}

/// Turns a preset name into a file name (without the extension) that Windows
/// accepts: forbidden characters become `_`, trailing dots and spaces go,
/// reserved device names get a `_` in front, and an empty result becomes
/// "Preset".
fn safe_file_stem(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let stem = replaced.trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return "Preset".to_string();
    }
    // Windows treats "CON.anything" as the device too, so check the part
    // before the first dot.
    let base = stem.split('.').next().unwrap_or(stem).trim_end_matches(' ');
    if RESERVED_NAMES
        .iter()
        .any(|reserved| base.eq_ignore_ascii_case(reserved))
    {
        format!("_{stem}")
    } else {
        stem.to_string()
    }
}

/// Writes `bytes` to a new file at `path` and flushes it to disk.
fn write_and_sync(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::{classic_pump, eval_points};

    /// Number of evenly spaced x values the range checks sample.
    const SAMPLES: usize = 1000;

    fn preset(name: &str) -> &'static FactoryPreset {
        FACTORY_PRESETS
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("no preset named {name}"))
    }

    fn gain(name: &str, x: f32) -> f32 {
        eval_points(preset(name).points, x)
    }

    #[test]
    fn there_are_eight_presets_in_order_with_unique_names() {
        let names: Vec<&str> = FACTORY_PRESETS.iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "Classic Pump",
                "Hard Cut",
                "Soft Swell",
                "Long Breath",
                "Gate",
                "Double Pump",
                "Reverse",
                "Flat",
            ]
        );
        for (i, name) in names.iter().enumerate() {
            assert!(!name.trim().is_empty(), "preset {i} has no name");
            assert!(!names[..i].contains(name), "{name} appears twice");
        }
    }

    #[test]
    fn every_preset_is_already_valid() {
        for p in FACTORY_PRESETS {
            assert_eq!(
                Curve::from_points(p.points).points,
                p.points,
                "normalize changed {}",
                p.name
            );
        }
    }

    #[test]
    fn classic_pump_sounds_like_the_old_hard_coded_curve() {
        for i in 0..=SAMPLES {
            let x = i as f32 / SAMPLES as f32;
            let preset = gain("Classic Pump", x);
            let old = classic_pump(x);
            assert!(
                (preset - old).abs() < 1e-6,
                "at x = {x}: preset {preset}, old curve {old}"
            );
        }
    }

    #[test]
    fn every_preset_stays_between_silence_and_full_volume() {
        for p in FACTORY_PRESETS {
            for i in 0..=SAMPLES {
                let x = i as f32 / SAMPLES as f32;
                let g = eval_points(p.points, x);
                assert!((0.0..=1.0).contains(&g), "{} at x = {x}: {g}", p.name);
            }
        }
    }

    #[test]
    fn flat_is_full_volume_everywhere() {
        for i in 0..=SAMPLES {
            let x = i as f32 / SAMPLES as f32;
            assert_eq!(gain("Flat", x), 1.0, "at x = {x}");
        }
    }

    #[test]
    fn gate_is_open_for_the_first_half_and_shut_for_the_second() {
        for x in [0.0, 0.1, 0.25, 0.4, 0.499] {
            assert_eq!(gain("Gate", x), 1.0, "at x = {x}");
        }
        for x in [0.501, 0.6, 0.75, 0.9, 0.999, 1.0] {
            assert_eq!(gain("Gate", x), 0.0, "at x = {x}");
        }
    }

    #[test]
    fn hard_cut_is_silent_for_a_quarter_then_comes_right_back() {
        for x in [0.0, 0.1, 0.2, 0.249] {
            assert_eq!(gain("Hard Cut", x), 0.0, "at x = {x}");
        }
        for x in [0.3, 0.5, 0.75, 1.0] {
            assert_eq!(gain("Hard Cut", x), 1.0, "at x = {x}");
        }
    }

    #[test]
    fn double_pump_dips_twice_per_cycle() {
        let mut dips = 0;
        let mut in_dip = false;
        for i in 0..SAMPLES {
            let x = i as f32 / SAMPLES as f32;
            let low = gain("Double Pump", x) < 0.5;
            if low && !in_dip {
                dips += 1;
            }
            in_dip = low;
        }
        assert_eq!(dips, 2);
        // Both dips reach silence, one on the beat and one halfway through.
        assert_eq!(gain("Double Pump", 0.0), 0.0);
        assert_eq!(gain("Double Pump", 0.5), 0.0);
    }

    #[test]
    fn reverse_starts_quiet_and_peaks_just_before_the_next_beat() {
        assert!(gain("Reverse", 0.0) < 0.1);
        assert!(gain("Reverse", 0.99) > 0.95);
        assert_eq!(gain("Reverse", 1.0), 1.0);
    }

    #[test]
    fn soft_swell_dips_only_part_way() {
        assert_eq!(gain("Soft Swell", 0.0), 0.6);
        assert_eq!(gain("Soft Swell", 0.75), 1.0);
    }

    #[test]
    fn long_breath_rises_over_almost_the_whole_cycle() {
        assert_eq!(gain("Long Breath", 0.0), 0.0);
        assert!(gain("Long Breath", 0.5) < 0.6);
        assert_eq!(gain("Long Breath", 0.9), 1.0);
    }

    // ---- User presets ----

    /// A fresh, empty folder for one test, removed when the test ends.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("ebb-presets-test-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn some_curve() -> Curve {
        Curve::from_points(&[
            bent(0.0, 0.0, 0.3),
            hold(0.4, 0.5),
            Point::new(0.6, 1.0),
            Point::new(1.0, 1.0),
        ])
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn format_error(result: Result<(String, Curve), PresetError>) -> String {
        match result {
            Err(PresetError::Format(reason)) => reason,
            other => panic!("expected a format error, got {other:?}"),
        }
    }

    #[test]
    fn a_saved_preset_loads_back_with_the_same_name_and_curve() {
        let dir = TempDir::new("round_trip");
        let curve = some_curve();
        let path = save_user_preset(dir.path(), "  My Pump ", &curve).unwrap();
        assert_eq!(path, dir.path().join("My Pump.ebb.json"));

        let (name, loaded) = load_user_preset(&path).unwrap();
        assert_eq!(name, "My Pump");
        assert_eq!(loaded, curve);
    }

    #[test]
    fn the_saved_file_follows_the_preset_format() {
        let dir = TempDir::new("file_format");
        let path = save_user_preset(dir.path(), "My Pump", &some_curve()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains('\n'), "not pretty-printed: {text}");

        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["format"], 1);
        assert_eq!(json["name"], "My Pump");
        let first = &json["points"][0];
        assert_eq!(first["x"], 0.0);
        assert_eq!(first["y"], 0.0);
        assert!((first["tension"].as_f64().unwrap() - 0.3).abs() < 1e-6);
        assert_eq!(first["mode"], "Curve");
        assert_eq!(json["points"][1]["mode"], "Hold");
        assert_eq!(json["points"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn saving_without_a_name_is_refused() {
        let dir = TempDir::new("no_name_save");
        let result = save_user_preset(dir.path(), "   ", &some_curve());
        assert!(matches!(result, Err(PresetError::Format(_))), "{result:?}");
        assert!(file_names(dir.path()).is_empty());
    }

    #[test]
    fn saving_creates_the_folder() {
        let dir = TempDir::new("creates_folder");
        let nested = dir.path().join("Ebb").join("presets");
        let path = save_user_preset(&nested, "Deep", &some_curve()).unwrap();
        assert!(path.is_file());
    }

    #[test]
    fn listing_sorts_by_name_ignoring_case_and_skips_other_files() {
        let dir = TempDir::new("listing");
        let curve = some_curve();
        for name in ["beta", "Alpha", "charlie", "Bravo"] {
            save_user_preset(dir.path(), name, &curve).unwrap();
        }
        fs::write(dir.path().join("notes.txt"), "not a preset").unwrap();
        fs::write(dir.path().join("other.json"), "{}").unwrap();
        fs::write(dir.path().join("broken.ebb.json"), "{ nope").unwrap();
        // The extension matches whatever its case.
        fs::write(
            dir.path().join("Shouty.EBB.JSON"),
            r#"{"format":1,"name":"delta","points":[]}"#,
        )
        .unwrap();

        let names: Vec<String> = list_user_presets(dir.path())
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Alpha", "beta", "Bravo", "charlie", "delta"]);
    }

    #[test]
    fn listed_presets_point_at_their_files() {
        let dir = TempDir::new("listed_paths");
        let path = save_user_preset(dir.path(), "One", &some_curve()).unwrap();
        assert_eq!(
            list_user_presets(dir.path()),
            [UserPreset {
                name: "One".to_string(),
                path
            }]
        );
    }

    #[test]
    fn a_missing_folder_lists_nothing() {
        let dir = TempDir::new("missing");
        assert!(list_user_presets(&dir.path().join("does not exist")).is_empty());
    }

    #[test]
    fn saving_the_same_name_again_overwrites_the_file() {
        let dir = TempDir::new("overwrite");
        let first = save_user_preset(dir.path(), "Mine", &some_curve()).unwrap();
        let flat = Curve::flat();
        let second = save_user_preset(dir.path(), "Mine", &flat).unwrap();
        assert_eq!(first, second);
        assert_eq!(file_names(dir.path()), ["Mine.ebb.json"]);
        assert_eq!(load_user_preset(&second).unwrap().1, flat);
    }

    #[test]
    fn file_names_avoid_what_windows_forbids() {
        assert_eq!(
            safe_file_stem(r#"a/b\c:d*e?f"g<h>i|j"#),
            "a_b_c_d_e_f_g_h_i_j"
        );
        assert_eq!(safe_file_stem("tab\there\u{1}"), "tab_here_");
        assert_eq!(safe_file_stem("Ends with dots. . ."), "Ends with dots");
        assert_eq!(safe_file_stem("..."), "Preset");
        assert_eq!(safe_file_stem("con"), "_con");
        assert_eq!(safe_file_stem("Lpt9"), "_Lpt9");
        assert_eq!(safe_file_stem("NUL.mix"), "_NUL.mix");
        assert_eq!(safe_file_stem("COM10"), "COM10");
        assert_eq!(safe_file_stem("Console"), "Console");
        assert_eq!(safe_file_stem("Plain Name"), "Plain Name");
    }

    #[test]
    fn odd_names_save_to_safe_files_but_keep_the_name_as_typed() {
        let dir = TempDir::new("odd_names");
        let curve = some_curve();
        for (typed, file) in [
            ("Kick: 1/4?", "Kick_ 1_4_.ebb.json"),
            ("aux", "_aux.ebb.json"),
            ("Dots...", "Dots.ebb.json"),
            ("???", "___.ebb.json"),
        ] {
            let path = save_user_preset(dir.path(), typed, &curve).unwrap();
            assert_eq!(path, dir.path().join(file), "for {typed:?}");
            assert_eq!(load_user_preset(&path).unwrap().0, typed);
        }
    }

    #[test]
    fn loading_refuses_an_unknown_format_number() {
        let dir = TempDir::new("wrong_format");
        let path = dir.path().join("future.ebb.json");
        fs::write(
            &path,
            r#"{"format":2,"name":"Future","points":"something new"}"#,
        )
        .unwrap();
        let reason = format_error(load_user_preset(&path));
        assert!(reason.contains("format"), "{reason}");
    }

    #[test]
    fn loading_refuses_bad_json() {
        let dir = TempDir::new("bad_json");
        let path = dir.path().join("bad.ebb.json");
        fs::write(&path, r#"{"format":1,"name":"Half"#).unwrap();
        format_error(load_user_preset(&path));

        fs::write(&path, r#"{"format":1,"name":"No points"}"#).unwrap();
        format_error(load_user_preset(&path));
    }

    #[test]
    fn loading_refuses_an_empty_name() {
        let dir = TempDir::new("empty_name");
        let path = dir.path().join("blank.ebb.json");
        for name in ["", "   "] {
            let json = format!(r#"{{"format":1,"name":"{name}","points":[]}}"#);
            fs::write(&path, json).unwrap();
            format_error(load_user_preset(&path));
        }
    }

    #[test]
    fn loading_a_missing_file_is_an_io_error() {
        let dir = TempDir::new("missing_file");
        let result = load_user_preset(&dir.path().join("gone.ebb.json"));
        assert!(matches!(result, Err(PresetError::Io(_))), "{result:?}");
    }

    #[test]
    fn a_hand_edited_file_loads_as_a_valid_curve() {
        let dir = TempDir::new("hand_edited");
        let path = dir.path().join("edited.ebb.json");
        // Unsorted, out of range, and missing both endpoints.
        fs::write(
            &path,
            r#"{
                "format": 1,
                "name": "Edited",
                "points": [
                    {"x": 0.7, "y": 1.5, "tension": 0.0, "mode": "Curve"},
                    {"x": 0.2, "y": -0.3, "tension": 4.0, "mode": "Hold"}
                ]
            }"#,
        )
        .unwrap();

        let (name, curve) = load_user_preset(&path).unwrap();
        assert_eq!(name, "Edited");
        let mut normalized = curve.clone();
        normalized.normalize();
        assert_eq!(curve, normalized, "loading did not normalize");
        assert_eq!(curve.points.first().unwrap().x, 0.0);
        assert_eq!(curve.points.last().unwrap().x, 1.0);
        assert!(curve.points.windows(2).all(|w| w[0].x < w[1].x));
        assert!(curve.points.iter().all(|p| (0.0..=1.0).contains(&p.y)));
    }

    #[test]
    fn errors_read_as_plain_messages() {
        let io = PresetError::from(std::io::Error::other("disk full"));
        assert_eq!(
            io.to_string(),
            "could not read or write the preset file: disk full"
        );
        let format = PresetError::Format("the preset has no name".to_string());
        assert_eq!(
            format.to_string(),
            "not a valid Ebb preset: the preset has no name"
        );
    }

    #[test]
    fn user_presets_live_in_ebb_presets() {
        let dir = user_presets_dir().expect("no config folder on this system");
        assert!(dir.ends_with(Path::new("Ebb").join("presets")), "{dir:?}");
    }
}
