//! Reuse 3D models that are already in the 3D library (the KiCad 3D library is
//! common there) instead of downloading EasyEDA's copy of the same package.
//!
//! A package symbol named by [`crate::cadence::allegro::package_footprint_name`]
//! (`r0402`, `sot23-5`, `lqfp48_7x7` ...) maps to KiCad's file name for the same
//! package (`R_0402_1005Metric.step`, `SOT-23-5.step`, `LQFP-48_7x7mm_P0.5mm.step`).
//! KiCad models sit on the board at the footprint origin in KiCad's zero
//! orientation: pin 1 (the cathode for diodes and LEDs) top left, pin 2 below it,
//! or to its right for two-pin parts. The rotation that puts the footprint's pins
//! in that order is the rotation the model needs.

use std::fs;
use std::path::{Path, PathBuf};

/// `.step` files of the 3D library, by lower-case file name.
#[derive(Debug, Default, Clone)]
pub struct LibraryModels {
    files: Vec<(String, PathBuf)>,
}

impl LibraryModels {
    /// Files in `root` and its sub-folders (three levels down, for libraries
    /// sorted into category folders). A library whose models were renamed (for
    /// example to short package names) and that keeps a rename log,
    /// `_rename_log.csv` (or the older `_IPC_rename_log.csv`) with
    /// `old_file,new_path` columns, is also searched
    /// by the old names, so KiCad's names still find the renamed files.
    pub fn scan(root: &Path) -> Self {
        let mut files = Vec::new();
        let mut dirs = vec![(root.to_path_buf(), 0usize)];
        while let Some((dir, depth)) = dirs.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
                if path.is_dir() {
                    if depth < 3 {
                        dirs.push((path, depth + 1));
                    }
                    continue;
                }
                if is_step(&path) {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        files.push((name.to_ascii_lowercase(), path.clone()));
                    }
                }
            }
        }
        files.extend(renamed(root));
        files.sort();
        files.dedup();
        Self { files }
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// The first file matching one of `names` (lower case, `*` = any text); among
    /// several matches of one name, the shortest.
    pub fn find_any(&self, names: &[String]) -> Option<&Path> {
        for name in names {
            let hit = self
                .files
                .iter()
                .filter(|(file, _)| glob(name, file))
                .min_by_key(|(file, _)| (file.len(), file.clone()));
            if let Some((_, path)) = hit {
                return Some(path);
            }
        }
        None
    }

    /// The library's model for the package symbol `footprint`, if it has one.
    pub fn find(&self, footprint: &str) -> Option<&Path> {
        self.find_pitched(footprint, None)
    }

    /// [`Self::find`] for a package whose lead pitch is `pitch` (mm, from its
    /// pads): sized families (SOIC, QFN, DFN ...) only match models of that
    /// pitch, so a 0.65 mm DFN-8 never gets a 0.5 mm one (C269266).
    pub fn find_pitched(&self, footprint: &str, pitch: Option<f64>) -> Option<&Path> {
        for pattern in kicad_names_pitched(footprint, pitch) {
            let hit = match &pattern {
                Name::Exact(name) => self.files.iter().find(|(file, _)| file == name),
                // Several KiCad variants (exposed pad sizes, pitches): the shortest name.
                Name::Prefix(prefix) => self
                    .files
                    .iter()
                    .filter(|(file, _)| {
                        file.starts_with(prefix.as_str()) && file.ends_with(".step")
                    })
                    .min_by_key(|(file, _)| (file.len(), file.clone())),
            };
            if let Some((_, path)) = hit {
                return Some(path);
            }
        }
        None
    }
}

fn is_step(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("step") || e.eq_ignore_ascii_case("stp"))
}

/// (old name in lower case, file) for every model of `root`'s rename log that
/// is still where the log says.
fn renamed(root: &Path) -> Vec<(String, PathBuf)> {
    let Some(text) = RENAME_LOGS
        .iter()
        .find_map(|name| fs::read_to_string(root.join(name)).ok())
    else {
        return Vec::new();
    };
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let columns: Vec<String> = csv_fields(header)
        .into_iter()
        .map(|c| c.trim().to_ascii_lowercase())
        .collect();
    let (Some(old), Some(new)) = (
        columns.iter().position(|c| c == "old_file"),
        columns.iter().position(|c| c == "new_path"),
    ) else {
        return Vec::new();
    };
    lines
        .filter_map(|line| {
            let fields = csv_fields(line);
            let (old, new) = (fields.get(old)?, fields.get(new)?);
            let path = root.join(new.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR));
            (is_step(&path) && path.is_file()).then(|| (old.to_ascii_lowercase(), path))
        })
        .collect()
}

/// The rename log a reorganised 3D library keeps next to its models: the
/// short-name one first, then the one of the earlier IPC-7351B renaming.
const RENAME_LOGS: [&str; 2] = ["_rename_log.csv", "_IPC_rename_log.csv"];

/// Fields of one CSV line (double quotes, `""` inside quotes).
fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

/// `pattern` with `*` wildcards matches all of `text`.
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || !text.ends_with(last) || text.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

#[derive(Debug, PartialEq, Eq)]
enum Name {
    Exact(String),
    Prefix(String),
}

/// KiCad file names for a package symbol name, most specific first (lower case).
#[cfg(test)]
fn kicad_names(footprint: &str) -> Vec<Name> {
    kicad_names_pitched(footprint, None)
}

/// `0.65` -> `0.65`, `0.50` -> `0.5`, `1.27` -> `1.27` (KiCad's file names).
fn pitch_text(mm: f64) -> String {
    let text = format!("{:.3}", (mm * 1000.0).round() / 1000.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// [`kicad_names`] with the lead pitch, when it is known, in the sized names.
fn kicad_names_pitched(footprint: &str, pitch: Option<f64>) -> Vec<Name> {
    let name = footprint.to_ascii_lowercase();
    let exact = |s: String| Name::Exact(format!("{}.step", s.to_ascii_lowercase()));
    let prefix = |s: String| Name::Prefix(s.to_ascii_lowercase());

    // Chip parts: r0402 -> R_0402_1005Metric.
    if let Some((family, code)) = split_letters_digits(&name) {
        let kicad = match family {
            "r" => Some("R"),
            "c" => Some("C"),
            "l" | "fb" => Some("L"),
            "led" => Some("LED"),
            "d" => Some("D"),
            "f" => Some("Fuse"),
            _ => None,
        };
        if let (Some(kicad), Some(metric)) = (kicad, metric_code(code)) {
            return vec![exact(format!("{kicad}_{code}_{metric}Metric"))];
        }
        if family == "sod" {
            return vec![exact(format!("D_SOD-{code}"))];
        }
    }
    // SOT families: sot23-5 -> SOT-23-5, sot23-3 -> SOT-23.
    if let Some(rest) = name.strip_prefix("sot") {
        let (size, pins) = rest.split_once('-').unwrap_or((rest, ""));
        if !size.is_empty() && size.chars().all(|c| c.is_ascii_digit()) {
            let mut names = Vec::new();
            if !pins.is_empty() {
                names.push(exact(format!("SOT-{size}-{pins}")));
            }
            names.push(exact(format!("SOT-{size}")));
            return names;
        }
    }
    // Sized families: sop8_4p9x3p9 -> SOIC-8_3.9x4.9mm_P*, lqfp48_7x7 -> LQFP-48_7x7mm_P*.
    if let Some((head, size)) = name.split_once('_') {
        if let (Some((family, pins)), Some((l, w))) =
            (split_letters_digits(head), size.split_once('x'))
        {
            let (l, w) = (l.replace('p', "."), w.replace('p', "."));
            let kicad: &[&str] = match family {
                "sop" | "soic" => &["SOIC"],
                "tssop" => &["TSSOP"],
                "msop" => &["MSOP"],
                "ssop" => &["SSOP"],
                "lqfp" => &["LQFP"],
                "tqfp" => &["TQFP"],
                "qfp" => &["QFP"],
                "qfn" | "vqfn" | "wqfn" | "uqfn" => &["QFN"],
                "dfn" | "tdfn" | "udfn" | "wdfn" => &["DFN"],
                _ => &[],
            };
            let p = pitch
                .map(|p| format!("p{}mm", pitch_text(p)))
                .unwrap_or_default();
            let mut names = Vec::new();
            for k in kicad {
                for (a, b) in [(&l, &w), (&w, &l)] {
                    names.push(prefix(format!("{k}-{pins}_{a}x{b}mm_{p}")));
                    names.push(prefix(format!("{k}-{pins}-1ep_{a}x{b}mm_{p}")));
                }
            }
            return names;
        }
    }
    Vec::new()
}

/// `r0402` -> ("r", "0402"), `sod323` -> ("sod", "323").
fn split_letters_digits(text: &str) -> Option<(&str, &str)> {
    let at = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = text.split_at(at);
    (!letters.is_empty()
        && letters.chars().all(|c| c.is_ascii_alphabetic())
        && digits.chars().all(|c| c.is_ascii_digit()))
    .then_some((letters, digits))
}

fn metric_code(imperial: &str) -> Option<&'static str> {
    Some(match imperial {
        "01005" => "0402",
        "0201" => "0603",
        "0402" => "1005",
        "0603" => "1608",
        "0805" => "2012",
        "1206" => "3216",
        "1210" => "3225",
        "1812" => "4532",
        "2010" => "5025",
        "2512" => "6332",
        _ => return None,
    })
}

/// Rotation (degrees, counter-clockwise) that turns a KiCad-oriented model onto
/// the footprint whose pads are `pads` (number, x, y in mm, Y up). `first` is
/// the pin KiCad puts first: pin 1, or the cathode of a diode / LED. `None` when
/// the pads do not fit KiCad's layout in exactly one orientation.
pub fn kicad_rotation(pads: &[(String, f64, f64)], first: &str) -> Option<f64> {
    const SAME: f64 = 0.3;
    let p1 = pads.iter().find(|p| p.0 == first)?;
    let (min_x, max_x, min_y, max_y) = pads.iter().fold(
        (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
        |(a, b, c, d), p| (a.min(p.1), b.max(p.1), c.min(p.2), d.max(p.2)),
    );
    let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let two_pin = pads.len() == 2;
    let second = if two_pin {
        pads.iter().find(|p| p.0 != first)?
    } else {
        pads.iter().find(|p| p.0 == "2")?
    };

    let mut fits = Vec::new();
    for quarter in 0..4 {
        // Rotate the footprint back by quarter * 90 degrees.
        let turn = |x: f64, y: f64| -> (f64, f64) {
            let (x, y) = (x - cx, y - cy);
            match quarter {
                0 => (x, y),
                1 => (y, -x),
                2 => (-x, -y),
                _ => (-y, x),
            }
        };
        let a = turn(p1.1, p1.2);
        let b = turn(second.1, second.2);
        let ok = if two_pin {
            a.0 < b.0 - SAME && (a.1 - b.1).abs() < SAME
        } else {
            let column_top = pads
                .iter()
                .map(|p| turn(p.1, p.2))
                .filter(|q| (q.0 - a.0).abs() < SAME)
                .map(|q| q.1)
                .fold(f64::MIN, f64::max);
            a.0 < -SAME && a.1 >= column_top - 1e-6 && (b.0 - a.0).abs() < SAME && b.1 < a.1 - 1e-6
        };
        if ok {
            fits.push(quarter as f64 * 90.0);
        }
    }
    (fits.len() == 1).then(|| fits[0])
}

/// The pin KiCad puts first: the cathode of a diode or LED (pin named K or
/// cathode), otherwise pin 1.
pub fn first_pin(pins: &[(String, String)], polarized: bool) -> String {
    if polarized {
        if let Some((number, _)) = pins.iter().find(|(_, name)| {
            let name = name.trim().to_ascii_uppercase();
            name == "K" || name == "CATHODE" || name == "KA" || name == "C" && pins.len() == 2
        }) {
            return number.clone();
        }
    }
    "1".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_models_are_found_by_their_old_names() {
        let root = std::env::temp_dir().join(format!("seex_renamed_{}", std::process::id()));
        let ics = root.join("07_ICs");
        fs::create_dir_all(&ics).unwrap();
        fs::write(ics.join("SOIC127P600X175-8N.step"), b"x").unwrap();
        fs::write(root.join("Flat.step"), b"x").unwrap();
        fs::write(
            root.join(RENAME_LOGS[0]),
            "\u{feff}old_file,new_path,category\n\
             SOIC-8_3.9x4.9mm_P1.27mm.step,07_ICs/SOIC127P600X175-8N.step,07_ICs\n\
             \"Gone, A.step\",07_ICs/GONE.step,07_ICs\n",
        )
        .unwrap();
        let library = LibraryModels::scan(&root);
        let hit = library.find_any(&["soic-8_3.9x*_p1.27mm*.step".to_string()]);
        assert_eq!(hit, Some(ics.join("SOIC127P600X175-8N.step").as_path()));
        assert!(library.find_any(&["flat.step".to_string()]).is_some());
        assert!(library.find_any(&["gone, a.step".to_string()]).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn globs_match_kicad_names() {
        assert!(glob(
            "soic-8_3.9x*_p1.27mm*.step",
            "soic-8_3.9x4.9mm_p1.27mm.step"
        ));
        assert!(!glob(
            "soic-8_3.9x*_p1.27mm*.step",
            "soic-8-1ep_3.9x4.9mm_p1.27mm.step"
        ));
        assert!(glob("d_smc.step", "d_smc.step"));
        assert!(glob(
            "qfn-56-1ep_7x7mm_p0.4mm_*.step",
            "qfn-56-1ep_7x7mm_p0.4mm_ep4x4mm.step"
        ));
    }

    fn pads(list: &[(&str, f64, f64)]) -> Vec<(String, f64, f64)> {
        list.iter()
            .map(|(n, x, y)| (n.to_string(), *x, *y))
            .collect()
    }

    #[test]
    fn names_follow_kicad() {
        assert_eq!(
            kicad_names("r0402"),
            vec![Name::Exact("r_0402_1005metric.step".into())]
        );
        assert_eq!(
            kicad_names("led0603"),
            vec![Name::Exact("led_0603_1608metric.step".into())]
        );
        assert_eq!(
            kicad_names("sod323"),
            vec![Name::Exact("d_sod-323.step".into())]
        );
        assert_eq!(
            kicad_names("sot23-3"),
            vec![
                Name::Exact("sot-23-3.step".into()),
                Name::Exact("sot-23.step".into())
            ]
        );
        assert_eq!(
            kicad_names("sot223-4")[1],
            Name::Exact("sot-223.step".into())
        );
        assert!(kicad_names("sop8_4p9x3p9").contains(&Name::Prefix("soic-8_3.9x4.9mm_".into())));
        assert!(kicad_names("qfn56_7x7").contains(&Name::Prefix("qfn-56-1ep_7x7mm_".into())));
        assert!(kicad_names("usb-c-smd_type-c-31-m-12").is_empty());
        assert!(
            kicad_names_pitched("dfn8_3x3", Some(0.65))
                .contains(&Name::Prefix("dfn-8-1ep_3x3mm_p0.65mm".into()))
        );
    }

    #[test]
    fn finds_shortest_variant() {
        let lib = LibraryModels {
            files: vec![
                (
                    "qfn-56-1ep_7x7mm_p0.4mm_ep3.2x3.2mm.step".into(),
                    PathBuf::from("a"),
                ),
                (
                    "qfn-56-1ep_7x7mm_p0.4mm_ep4x4mm.step".into(),
                    PathBuf::from("b"),
                ),
                ("r_0402_1005metric.step".into(), PathBuf::from("r")),
            ],
        };
        assert_eq!(lib.find("qfn56_7x7"), Some(Path::new("b")));
        assert_eq!(lib.find("r0402"), Some(Path::new("r")));
        assert_eq!(lib.find("c0402"), None);
    }

    #[test]
    fn rotation_puts_pin_one_top_left() {
        // KiCad SOT-23-5 itself: pins 1-3 left (top to bottom), 4-5 right.
        let kicad = pads(&[
            ("1", -1.1, 0.95),
            ("2", -1.1, 0.0),
            ("3", -1.1, -0.95),
            ("4", 1.1, -0.95),
            ("5", 1.1, 0.95),
        ]);
        assert_eq!(kicad_rotation(&kicad, "1"), Some(0.0));
        // LTH7R (EasyEDA "BR"): pins 1-3 on the right, bottom to top -> 180.
        let br = pads(&[
            ("1", 1.1, -0.95),
            ("2", 1.1, 0.0),
            ("3", 1.1, 0.95),
            ("4", -1.1, 0.95),
            ("5", -1.1, -0.95),
        ]);
        assert_eq!(kicad_rotation(&br, "1"), Some(180.0));
        // DW02R (EasyEDA "BL"): pins 1-3 along the bottom, left to right -> 90.
        let bl = pads(&[
            ("1", -0.95, -1.1),
            ("2", 0.0, -1.1),
            ("3", 0.95, -1.1),
            ("4", 0.95, 1.1),
            ("5", -0.95, 1.1),
        ]);
        assert_eq!(kicad_rotation(&bl, "1"), Some(90.0));
        // Two pins: first pin on the left.
        let r = pads(&[("1", -0.5, 0.0), ("2", 0.5, 0.0)]);
        assert_eq!(kicad_rotation(&r, "1"), Some(0.0));
        assert_eq!(kicad_rotation(&r, "2"), Some(180.0));
        // A mirrored layout (pin 2 above pin 1) does not fit.
        let mirrored = pads(&[
            ("1", -1.1, -0.95),
            ("2", -1.1, 0.0),
            ("3", -1.1, 0.95),
            ("4", 1.1, 0.95),
            ("5", 1.1, -0.95),
        ]);
        assert_eq!(kicad_rotation(&mirrored, "1"), None);
    }

    #[test]
    fn cathode_goes_first() {
        let pins = vec![
            ("1".to_string(), "A".to_string()),
            ("2".to_string(), "K".to_string()),
        ];
        assert_eq!(first_pin(&pins, true), "2");
        assert_eq!(first_pin(&pins, false), "1");
        let numbered = vec![
            ("1".to_string(), "1".to_string()),
            ("2".to_string(), "2".to_string()),
        ];
        assert_eq!(first_pin(&numbered, true), "1");
    }
}
