//! Editing local libraries: removing components from Altium and KiCad
//! libraries (symbols, footprints, their unused 3D models and manifest rows).
//!
//! The UI always asks first; these functions only touch the library that owns
//! the selected parts. Every file is rewritten next to the original and swapped
//! in only after the new content was written completely.

use crate::error::{AppError, Result};
use crate::kicad::sexpr::{self, Node};
use crate::library_catalog::{
    LibraryEntry, LibraryPart, manifest_path, read_manifest, write_manifest,
};
use std::collections::BTreeSet;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoveSummary {
    /// How many library files (symbol, footprint, 3D model) changed or were removed.
    pub files_changed: usize,
    /// Whether the sidecar manifest was updated.
    pub manifest_updated: bool,
}

/// Removes the selected components from `entry` in place.
///
/// Components are matched by their LCSC id when they have one, and by their
/// component name otherwise (plain KiCad/Altium libraries often have no LCSC
/// ids at all).
///
/// * Altium: the symbol is removed from the `.SchLib` and the matching
///   footprint from the `.PcbLib`.
/// * KiCad: the symbol is removed from the `.kicad_sym`, its referenced
///   footprint (and same-named footprints) are deleted from `.pretty`, and 3D
///   models no remaining footprint uses are deleted from `.3dshapes`.
/// * Cadence `.olb` files cannot be edited offline, so they are refused.
pub fn remove_parts(entry: &LibraryEntry, parts: &[LibraryPart]) -> Result<RemoveSummary> {
    let wanted = Wanted::from_parts(parts);
    if wanted.is_empty() {
        return Err(AppError::Other("select at least one component".into()));
    }
    if entry.target == "cadence" {
        return Err(AppError::Other(
            "Cadence libraries are read-only here; remove parts in OrCAD Capture instead".into(),
        ));
    }
    if !entry.directory.is_dir() {
        return Err(AppError::Other(format!(
            "library folder is missing: {}",
            entry.directory.display()
        )));
    }

    let mut summary = match entry.target.as_str() {
        "kicad" => remove_kicad(entry, &wanted)?,
        _ => remove_altium(entry, &wanted)?,
    };
    summary.manifest_updated = update_manifest(entry, &wanted.ids)?;
    Ok(summary)
}

#[derive(Default)]
struct Wanted {
    /// Uppercase LCSC ids.
    ids: BTreeSet<String>,
    /// Lowercase component names (used when there is no LCSC id).
    names: BTreeSet<String>,
}

impl Wanted {
    fn from_parts(parts: &[LibraryPart]) -> Self {
        let mut wanted = Self::default();
        for part in parts {
            let id = part.id.trim().to_ascii_uppercase();
            if !id.is_empty() {
                wanted.ids.insert(id);
            }
            let name = part.name.trim().to_ascii_lowercase();
            if !name.is_empty() {
                wanted.names.insert(name);
            }
        }
        wanted
    }

    fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.names.is_empty()
    }

    fn matches_name(&self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        self.names.contains(&name.to_ascii_lowercase())
            || (!self.ids.is_empty() && name_matches_ids(name, &self.ids))
    }
}

fn is_id_property_key(key: &str) -> bool {
    matches!(
        key.trim().to_ascii_lowercase().as_str(),
        "lcsc"
            | "lcsc part"
            | "lcsc part #"
            | "lcsc part number"
            | "lcsc id"
            | "supplier part"
            | "supplier part number"
            | "supplier part number 1"
            | "seex_component_id"
            | "npnp_component_id"
    )
}

/// Matches an Altium/KiCad record name such as `RES_C2040` or `Part_C2040`.
fn name_matches_ids(name: &str, ids: &BTreeSet<String>) -> bool {
    let upper = name.to_ascii_uppercase();
    if ids.contains(upper.trim()) {
        return true;
    }
    if ids
        .iter()
        .any(|id| upper.ends_with(&format!("_{id}")) || upper.contains(&format!("_{id}_")))
    {
        return true;
    }
    crate::extract::extract_lcsc_ids(name)
        .iter()
        .any(|id| ids.contains(&id.to_ascii_uppercase()))
}

fn property_matches(node: &Node, ids: &BTreeSet<String>) -> bool {
    if ids.is_empty() {
        return false;
    }
    for child in &node.children {
        if child.head() == Some("property") {
            let key = child.value(1).unwrap_or("");
            if is_id_property_key(key)
                && let Some(value) = child.value(2)
                && ids.contains(&value.trim().to_ascii_uppercase())
            {
                return true;
            }
        }
    }
    false
}

fn kicad_node_matches(node: &Node, wanted: &Wanted) -> bool {
    node.value(1).is_some_and(|name| wanted.matches_name(name))
        || property_matches(node, &wanted.ids)
}

/// The footprint reference from a KiCad symbol's `Footprint` property, as the
/// footprint name without its library prefix.
fn kicad_footprint_reference(node: &Node) -> Option<String> {
    for child in &node.children {
        if child.head() == Some("property") && child.value(1) == Some("Footprint") {
            let value = child.value(2)?.trim();
            let name = value
                .rsplit_once(':')
                .map(|(_, name)| name)
                .unwrap_or(value);
            let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
            if !name.is_empty() {
                return Some(name.to_ascii_lowercase());
            }
        }
    }
    None
}

fn file_ext(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn read_sexpr(path: &Path) -> Result<(String, Node)> {
    let text = fs::read_to_string(path)?;
    let root = sexpr::parse(&text)
        .map_err(|error| AppError::Other(format!("{}: {error}", path.display())))?;
    Ok((text, root))
}

/// Deletes a node together with its own line when it sits on a line by itself,
/// so the rewritten file does not fill up with blank lines.
fn deletion_span(text: &str, span: &Range<usize>) -> Range<usize> {
    let bytes = text.as_bytes();
    let mut line_start = span.start;
    while line_start > 0 && matches!(bytes[line_start - 1], b' ' | b'\t') {
        line_start -= 1;
    }
    if line_start == 0 || bytes[line_start - 1] == b'\n' {
        let mut end = span.end;
        while end < bytes.len() && matches!(bytes[end], b' ' | b'\t') {
            end += 1;
        }
        if end < bytes.len() && bytes[end] == b'\r' {
            end += 1;
        }
        if end < bytes.len() && bytes[end] == b'\n' {
            end += 1;
        }
        line_start..end
    } else {
        span.clone()
    }
}

#[derive(Default)]
struct RemovedSymbols {
    changed: bool,
    /// Lowercase footprint names referenced by removed symbols.
    footprint_names: BTreeSet<String>,
    /// Lowercase symbol names removed (same-named footprints are removed too).
    symbol_names: BTreeSet<String>,
}

fn remove_symbols_from_file(path: &Path, wanted: &Wanted) -> Result<RemovedSymbols> {
    let mut removed = RemovedSymbols::default();
    let (text, root) = read_sexpr(path)?;
    if root.head() != Some("kicad_symbol_lib") {
        return Err(AppError::Other(format!(
            "{}: not a KiCad symbol library",
            path.display()
        )));
    }
    let symbols: Vec<&Node> = root
        .children
        .iter()
        .filter(|node| node.head() == Some("symbol"))
        .collect();
    let mut removed_names: BTreeSet<String> = BTreeSet::new();
    let mut remove = vec![false; symbols.len()];
    for (index, symbol) in symbols.iter().enumerate() {
        if kicad_node_matches(symbol, wanted) {
            remove[index] = true;
            if let Some(name) = symbol.value(1) {
                removed_names.insert(name.to_ascii_lowercase());
                removed.symbol_names.insert(name.to_ascii_lowercase());
            }
            if let Some(footprint) = kicad_footprint_reference(symbol) {
                removed.footprint_names.insert(footprint);
            }
        }
    }
    // Drop derived symbols whose parent symbol was removed, so the library
    // never points at a missing `extends` target.
    loop {
        let mut progressed = false;
        for (index, symbol) in symbols.iter().enumerate() {
            if remove[index] {
                continue;
            }
            let parent = symbol
                .children
                .iter()
                .find(|child| child.head() == Some("extends"))
                .and_then(|child| child.value(1));
            if parent.is_some_and(|parent| removed_names.contains(&parent.to_ascii_lowercase())) {
                remove[index] = true;
                if let Some(name) = symbol.value(1) {
                    removed_names.insert(name.to_ascii_lowercase());
                    removed.symbol_names.insert(name.to_ascii_lowercase());
                }
                if let Some(footprint) = kicad_footprint_reference(symbol) {
                    removed.footprint_names.insert(footprint);
                }
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    let edits: Vec<(Range<usize>, String)> = symbols
        .iter()
        .zip(remove)
        .filter(|(_, removed)| *removed)
        .map(|(symbol, _)| (deletion_span(&text, &symbol.span), String::new()))
        .collect();
    if edits.is_empty() {
        return Ok(removed);
    }
    let updated = sexpr::replace(&text, edits);
    replace_text_file(path, &updated)?;
    removed.changed = true;
    Ok(removed)
}

fn model_references(path: &Path) -> Vec<String> {
    let Ok((_, root)) = read_sexpr(path) else {
        return Vec::new();
    };
    root.children
        .iter()
        .filter(|child| child.head() == Some("model"))
        .filter_map(|child| child.value(1))
        .filter_map(|reference| {
            let normalized = reference.replace('\\', "/");
            let name = normalized.rsplit('/').next()?;
            (!name.trim().is_empty()).then(|| name.to_ascii_lowercase())
        })
        .collect()
}

fn remove_kicad(entry: &LibraryEntry, wanted: &Wanted) -> Result<RemoveSummary> {
    let mut summary = RemoveSummary::default();
    let mut deleted_models: BTreeSet<String> = BTreeSet::new();
    let mut removed_symbols = RemovedSymbols::default();

    for file in &entry.files {
        if file_ext(file) == "kicad_sym" && file.is_file() {
            let removed = remove_symbols_from_file(file, wanted)?;
            if removed.changed {
                summary.files_changed += 1;
            }
            removed_symbols.symbol_names.extend(removed.symbol_names);
            removed_symbols
                .footprint_names
                .extend(removed.footprint_names);
        }
    }

    for file in &entry.files {
        if file_ext(file) != "pretty" || !file.is_dir() {
            continue;
        }
        let Ok(read) = fs::read_dir(file) else {
            continue;
        };
        for child in read.flatten() {
            let path = child.path();
            if !path.is_file() || file_ext(&path) != "kicad_mod" {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let matches = removed_symbols.footprint_names.contains(&stem)
                || removed_symbols.symbol_names.contains(&stem)
                || wanted.matches_name(&stem)
                || read_sexpr(&path)
                    .map(|(_, root)| kicad_node_matches(&root, wanted))
                    .unwrap_or(false);
            if matches {
                for reference in model_references(&path) {
                    deleted_models.insert(reference);
                }
                fs::remove_file(&path)?;
                summary.files_changed += 1;
            }
        }
    }

    if !deleted_models.is_empty() {
        // Keep any model that a footprint still in the library refers to.
        let mut still_used: BTreeSet<String> = BTreeSet::new();
        for file in &entry.files {
            if file_ext(file) == "pretty" && file.is_dir() {
                if let Ok(read) = fs::read_dir(file) {
                    for child in read.flatten() {
                        let path = child.path();
                        if path.is_file() && file_ext(&path) == "kicad_mod" {
                            still_used.extend(model_references(&path));
                        }
                    }
                }
            }
        }
        let removable: BTreeSet<String> = deleted_models.difference(&still_used).cloned().collect();
        if !removable.is_empty() {
            for file in &entry.files {
                if file_ext(file) == "3dshapes" && file.is_dir() {
                    if let Ok(read) = fs::read_dir(file) {
                        for child in read.flatten() {
                            let path = child.path();
                            if !path.is_file() {
                                continue;
                            }
                            let name = path
                                .file_name()
                                .and_then(|value| value.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if removable.contains(&name) && fs::remove_file(&path).is_ok() {
                                summary.files_changed += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(summary)
}

fn remove_altium(entry: &LibraryEntry, wanted: &Wanted) -> Result<RemoveSummary> {
    let mut summary = RemoveSummary::default();
    let mut removed_footprints: BTreeSet<String> = BTreeSet::new();
    let mut remaining_footprints: BTreeSet<String> = BTreeSet::new();

    // Pass 1: remove matching symbols from .SchLib files and remember which
    // footprints they referenced (MODELNAME) and which ones the kept symbols
    // still reference.
    for file in &entry.files {
        if !file.is_file() || file_ext(file) != "schlib" {
            continue;
        }
        let records = crate::altium::merge::read_schlib_records(file)?;
        let before = records.len();
        let mut kept = Vec::with_capacity(records.len());
        for record in records {
            let identity_matches = record
                .identity
                .as_ref()
                .is_some_and(|id| wanted.ids.contains(&id.to_ascii_uppercase()));
            let matches = identity_matches || wanted.matches_name(&record.name);
            let footprints = crate::altium::merge::schlib_footprint_model_names(&record.data);
            if matches {
                for name in footprints {
                    removed_footprints.insert(name.trim().to_ascii_lowercase());
                }
            } else {
                for name in footprints {
                    remaining_footprints.insert(name.trim().to_ascii_lowercase());
                }
                kept.push(record);
            }
        }
        if kept.len() == before {
            continue;
        }
        if kept.is_empty() {
            fs::remove_file(file)?;
        } else {
            let temp = temp_sibling(file);
            crate::altium::merge::write_schlib_records(&kept, &temp)?;
            swap_in(&temp, file)?;
        }
        summary.files_changed += 1;
    }

    // Pass 2: remove matching footprints from .PcbLib files. A footprint that
    // was linked from a removed symbol is deleted too, unless a remaining
    // symbol still points at the same footprint.
    for file in &entry.files {
        if !file.is_file() || file_ext(file) != "pcblib" {
            continue;
        }
        let mut library = crate::altium::merge::read_pcblib_records(file)?;
        let before = library.components.len();
        library.components.retain(|component| {
            if wanted.matches_name(&component.name) {
                return false;
            }
            let name = component.name.trim().to_ascii_lowercase();
            !(removed_footprints.contains(&name) && !remaining_footprints.contains(&name))
        });
        if library.components.len() == before {
            continue;
        }
        if library.components.is_empty() {
            fs::remove_file(file)?;
        } else {
            let temp = temp_sibling(file);
            crate::altium::merge::write_pcblib_records(&library, &temp)?;
            swap_in(&temp, file)?;
        }
        summary.files_changed += 1;
    }
    Ok(summary)
}

fn update_manifest(entry: &LibraryEntry, wanted_ids: &BTreeSet<String>) -> Result<bool> {
    if !entry.has_manifest || wanted_ids.is_empty() {
        return Ok(false);
    }
    let path = manifest_path(&entry.directory, &entry.name);
    let Some(mut manifest) = read_manifest(&path) else {
        return Ok(false);
    };
    let parts_before = manifest.parts.len();
    let failed_before = manifest.failed_ids.len();
    manifest.parts.retain(|id| {
        let id = id.trim().to_ascii_uppercase();
        !wanted_ids.contains(&id)
    });
    manifest.failed_ids.retain(|id| {
        let id = id.trim().to_ascii_uppercase();
        !wanted_ids.contains(&id)
    });
    if manifest.parts.len() == parts_before && manifest.failed_ids.len() == failed_before {
        return Ok(false);
    }
    manifest.total = manifest.parts.len();
    manifest.success = manifest.parts.len();
    manifest.skipped = 0;
    manifest.failed = manifest.failed_ids.len();
    write_manifest(&entry.directory, &manifest)?;
    Ok(true)
}

fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

fn temp_sibling(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("library");
    path.with_file_name(format!(
        ".{name}.seex-tmp-{}-{}",
        std::process::id(),
        stamp()
    ))
}

/// Moves `temp` over `destination`, keeping the old file until the new one is
/// in place so a failed swap leaves the library untouched.
fn swap_in(temp: &Path, destination: &Path) -> Result<()> {
    let backup = destination.with_file_name(format!(
        ".{}.seex-old-{}-{}",
        destination
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("library"),
        std::process::id(),
        stamp()
    ));
    let had_destination = destination.exists();
    if had_destination {
        fs::rename(destination, &backup)?;
    }
    match fs::rename(temp, destination) {
        Ok(()) => {
            if had_destination {
                let _ = fs::remove_file(&backup);
            }
            Ok(())
        }
        Err(error) => {
            if had_destination {
                let _ = fs::rename(&backup, destination);
            }
            let _ = fs::remove_file(temp);
            Err(error.into())
        }
    }
}

fn replace_text_file(path: &Path, text: &str) -> Result<()> {
    let temp = temp_sibling(path);
    fs::write(&temp, text)?;
    swap_in(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_catalog::{LibraryEntry, LibraryPart, record_export_manifest, scan};

    fn part(id: &str, name: &str) -> LibraryPart {
        LibraryPart {
            id: id.to_string(),
            name: name.to_string(),
            ..Default::default()
        }
    }

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "seex-libedit-{tag}-{}-{}",
            std::process::id(),
            stamp()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn kicad_fixture(root: &Path) -> LibraryEntry {
        let dir = root.join("libs");
        fs::create_dir_all(dir.join("demo.pretty")).unwrap();
        fs::create_dir_all(dir.join("demo.3dshapes")).unwrap();
        let symbols = "(kicad_symbol_lib (version 20231120) (generator seex)\n\
  (symbol \"Res_C2040\"\n\
    (property \"LCSC Part\" \"C2040\")\n\
    (property \"Description\" \"Resistor\")\n\
    (symbol \"Res_C2040_0_1\" (rectangle (start 0 0) (end 1 1))))\n\
  (symbol \"Cap_C428472\"\n\
    (property \"LCSC Part\" \"C428472\")\n\
    (property \"Description\" \"Capacitor\")\n\
    (symbol \"Cap_C428472_0_1\" (rectangle (start 0 0) (end 1 1))))\n\
)\n";
        fs::write(dir.join("demo.kicad_sym"), symbols).unwrap();
        let footprint = |name: &str, model: &str| {
            format!(
                "(footprint \"{name}\" (version 20221018) (generator seex)\n\
  (layer \"F.Cu\")\n\
  (model \"${{demo}}/demo.3dshapes/{model}\" (offset (xyz 0 0 0)))\n)\n"
            )
        };
        fs::write(
            dir.join("demo.pretty").join("Res_C2040.kicad_mod"),
            footprint("Res_C2040", "Res_C2040.step"),
        )
        .unwrap();
        fs::write(
            dir.join("demo.pretty").join("Cap_C428472.kicad_mod"),
            footprint("Cap_C428472", "Cap_C428472.step"),
        )
        .unwrap();
        fs::write(dir.join("demo.3dshapes").join("Res_C2040.step"), "step-a").unwrap();
        fs::write(dir.join("demo.3dshapes").join("Cap_C428472.step"), "step-b").unwrap();
        record_export_manifest(
            "kicad",
            "demo",
            &dir.to_string_lossy(),
            &["C2040".to_string(), "C428472".to_string()],
            "Total: 2 | Skipped: 0 | Success: 2 | Failed: 0",
            false,
        )
        .unwrap();
        scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "demo")
            .unwrap()
    }

    #[test]
    fn removing_a_kicad_part_deletes_symbol_footprint_model_and_manifest_row() {
        let root = temp_root("kicad");
        let entry = kicad_fixture(&root);
        let summary = remove_parts(&entry, &[part("C2040", "")]).unwrap();
        assert!(summary.manifest_updated);
        assert!(summary.files_changed >= 3);
        let dir = entry.directory.clone();
        let symbols = fs::read_to_string(dir.join("demo.kicad_sym")).unwrap();
        assert!(!symbols.contains("C2040"));
        assert!(symbols.contains("C428472"));
        assert!(!dir.join("demo.pretty").join("Res_C2040.kicad_mod").exists());
        assert!(
            dir.join("demo.pretty")
                .join("Cap_C428472.kicad_mod")
                .exists()
        );
        assert!(!dir.join("demo.3dshapes").join("Res_C2040.step").exists());
        assert!(dir.join("demo.3dshapes").join("Cap_C428472.step").exists());
        let manifest = read_manifest(&manifest_path(&dir, "demo")).unwrap();
        assert_eq!(manifest.parts, vec!["C428472".to_string()]);
        let fresh = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "demo")
            .unwrap();
        assert_eq!(fresh.parts.len(), 1);
        assert_eq!(fresh.parts[0].id, "C428472");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_the_last_kicad_symbol_leaves_a_valid_empty_library() {
        let root = temp_root("kicad-last");
        let entry = kicad_fixture(&root);
        remove_parts(&entry, &[part("C2040", ""), part("C428472", "")]).unwrap();
        let text = fs::read_to_string(entry.directory.join("demo.kicad_sym")).unwrap();
        let parsed = sexpr::parse(&text).unwrap();
        assert_eq!(parsed.head(), Some("kicad_symbol_lib"));
        assert!(
            parsed
                .children
                .iter()
                .all(|child| child.head() != Some("symbol"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_altium_part_drops_symbol_and_footprint_but_keeps_others() {
        let root = temp_root("altium");
        let dir = root.join("altium");
        fs::create_dir_all(&dir).unwrap();
        use crate::altium::schlib::{
            SchlibMetadata, SchlibParameter, build_component_from_payload_with_metadata,
        };
        let symbol_payload: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/easyeda_symbol.json")).unwrap();
        let make_component = |name: &str, id: &str| {
            let metadata = SchlibMetadata {
                description: Some(format!("Part {id}")),
                designator: Some("U?".to_string()),
                comment: Some(name.to_string()),
                parameters: vec![SchlibParameter {
                    name: "SEEX_COMPONENT_ID".to_string(),
                    value: id.to_string(),
                }],
                footprint_model_name: None,
                footprint_library_file: None,
            };
            build_component_from_payload_with_metadata(&symbol_payload, name, &metadata).unwrap()
        };
        let sch_records = [
            crate::altium::merge::schlib_record_from_component(&make_component(
                "Part_C2040",
                "C2040",
            ))
            .unwrap(),
            crate::altium::merge::schlib_record_from_component(&make_component(
                "Part_C428472",
                "C428472",
            ))
            .unwrap(),
        ];
        crate::altium::merge::write_schlib_records(&sch_records, &dir.join("demo.SchLib")).unwrap();

        let footprint_payload: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/easyeda_footprint.json")).unwrap();
        let mut library = crate::altium::pcblib::PcbLibrary::default();
        for name in ["Part_C2040", "Part_C428472"] {
            let built =
                crate::altium::footprint::build_pcblib_from_payload(&footprint_payload, name, None)
                    .unwrap();
            let mut components = built.components;
            components[0].name = name.to_string();
            library.components.extend(components);
        }
        let records = crate::altium::merge::pcblib_records_from_library(&library).unwrap();
        crate::altium::merge::write_pcblib_records(&records, &dir.join("demo.PcbLib")).unwrap();
        record_export_manifest(
            "altium",
            "demo",
            &dir.to_string_lossy(),
            &["C2040".to_string(), "C428472".to_string()],
            "Total: 2 | Skipped: 0 | Success: 2 | Failed: 0",
            false,
        )
        .unwrap();

        let entry = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "demo")
            .unwrap();
        remove_parts(&entry, &[part("C2040", "")]).unwrap();
        let sch = crate::altium::merge::read_schlib_records(&dir.join("demo.SchLib")).unwrap();
        assert_eq!(sch.len(), 1);
        assert_eq!(sch[0].name, "Part_C428472");
        let pcb = crate::altium::merge::read_pcblib_records(&dir.join("demo.PcbLib")).unwrap();
        assert_eq!(pcb.components.len(), 1);
        assert!(
            pcb.components
                .iter()
                .all(|component| component.name != "Part_C2040")
        );
        let manifest = read_manifest(&manifest_path(&dir, "demo")).unwrap();
        assert_eq!(manifest.parts, vec!["C428472".to_string()]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_altium_symbol_also_removes_its_package_footprint() {
        let root = temp_root("altium-links");
        let dir = root.join("real");
        fs::create_dir_all(&dir).unwrap();
        use crate::altium::schlib::{
            SchlibMetadata, SchlibParameter, build_component_from_payload_with_metadata,
        };
        let symbol_payload: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/easyeda_symbol.json")).unwrap();
        let footprint_payload: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/easyeda_footprint.json")).unwrap();
        let ufqfn = "UFQFPN-28_L4.0-W4.0-P0.50-BL";
        let lqfp = "LQFP-48_L7.0-W7.0-P0.50-LS9.0-BL";
        let make_component = |name: &str, id: &str, footprint: &str| {
            let metadata = SchlibMetadata {
                description: Some(format!("Real part {id}")),
                designator: Some("U?".to_string()),
                comment: Some(name.to_string()),
                parameters: vec![SchlibParameter {
                    name: "SEEX_COMPONENT_ID".to_string(),
                    value: id.to_string(),
                }],
                footprint_model_name: Some(footprint.to_string()),
                footprint_library_file: Some("real.PcbLib".to_string()),
            };
            build_component_from_payload_with_metadata(&symbol_payload, name, &metadata).unwrap()
        };
        let sch_records = [
            crate::altium::merge::schlib_record_from_component(&make_component(
                "STM32G031G8U6",
                "C432211",
                ufqfn,
            ))
            .unwrap(),
            crate::altium::merge::schlib_record_from_component(&make_component(
                "STM32F103CBT6",
                "C8304",
                lqfp,
            ))
            .unwrap(),
            crate::altium::merge::schlib_record_from_component(&make_component(
                "STM32F103C8T6",
                "C8734",
                lqfp,
            ))
            .unwrap(),
        ];
        crate::altium::merge::write_schlib_records(&sch_records, &dir.join("real.SchLib")).unwrap();

        let mut pcb_library = crate::altium::pcblib::PcbLibrary::default();
        for name in [ufqfn, lqfp, "Orphan_Footprint"] {
            let mut built =
                crate::altium::footprint::build_pcblib_from_payload(&footprint_payload, name, None)
                    .unwrap();
            built.components[0].name = name.to_string();
            pcb_library.components.extend(built.components);
        }
        let pcb_records = crate::altium::merge::pcblib_records_from_library(&pcb_library).unwrap();
        crate::altium::merge::write_pcblib_records(&pcb_records, &dir.join("real.PcbLib")).unwrap();
        record_export_manifest(
            "altium",
            "real",
            &dir.to_string_lossy(),
            &[
                "C432211".to_string(),
                "C8304".to_string(),
                "C8734".to_string(),
            ],
            "Total: 3 | Skipped: 0 | Success: 3 | Failed: 0",
            false,
        )
        .unwrap();

        let entry = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "real")
            .unwrap();
        assert_eq!(entry.parts.len(), 4);
        assert_eq!(entry.parts[0].id, "C432211");
        assert_eq!(entry.parts[0].name, "STM32G031G8U6");
        assert_eq!(entry.parts[3].id, "");
        assert_eq!(entry.parts[3].name, "Orphan_Footprint");

        // A footprint-only entry (for example left behind by an older buggy
        // removal) is listed and can be removed by itself without touching
        // the schematic symbols.
        remove_parts(&entry, &[part("", "Orphan_Footprint")]).unwrap();
        assert_eq!(
            crate::altium::merge::read_schlib_records(&dir.join("real.SchLib"))
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            crate::altium::merge::read_pcblib_records(&dir.join("real.PcbLib"))
                .unwrap()
                .components
                .len(),
            2
        );

        // Remove the STM32G031G8U6 symbol: its UFQFPN-28 footprint goes too,
        // while LQFP-48 stays because the other two symbols still use it.
        remove_parts(&entry, &[part("C432211", "STM32G031G8U6")]).unwrap();
        let sch = crate::altium::merge::read_schlib_records(&dir.join("real.SchLib")).unwrap();
        assert_eq!(sch.len(), 2);
        assert!(sch.iter().all(|record| record.name != "STM32G031G8U6"));
        let pcb = crate::altium::merge::read_pcblib_records(&dir.join("real.PcbLib")).unwrap();
        assert_eq!(pcb.components.len(), 1);
        assert_eq!(pcb.components[0].name, lqfp);

        // Removing one of the two symbols sharing LQFP-48 must keep the
        // footprint for the remaining symbol.
        let entry = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "real")
            .unwrap();
        remove_parts(&entry, &[part("C8304", "STM32F103CBT6")]).unwrap();
        let pcb = crate::altium::merge::read_pcblib_records(&dir.join("real.PcbLib")).unwrap();
        assert_eq!(pcb.components.len(), 1);
        assert_eq!(pcb.components[0].name, lqfp);

        // Removing the last symbol that uses the footprint removes it and the
        // now-empty library files.
        let entry = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "real")
            .unwrap();
        remove_parts(&entry, &[part("C8734", "STM32F103C8T6")]).unwrap();
        assert!(!dir.join("real.SchLib").exists());
        assert!(!dir.join("real.PcbLib").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_named_kicad_symbols_works_without_lcsc_ids() {
        let root = temp_root("named");
        let dir = root.join("project");
        fs::create_dir_all(dir.join("project.pretty")).unwrap();
        let symbols = "(kicad_symbol_lib (version 20231120) (generator kicad)\n\
  (symbol \"GND\" (property \"Description\" \"Power symbol for rail GND\")\n\
    (symbol \"GND_0_1\" (rectangle (start 0 0) (end 1 1))))\n\
  (symbol \"PAD2\" (property \"Footprint\" \"proj:Pad2_Footprint\")\n\
    (property \"Description\" \"Solder pad pair\")\n\
    (symbol \"PAD2_0_1\" (rectangle (start 0 0) (end 1 1))))\n\
)\n";
        fs::write(dir.join("project.kicad_sym"), symbols).unwrap();
        for name in ["GND", "Pad2_Footprint", "Other"] {
            fs::write(
                dir.join("project.pretty").join(format!("{name}.kicad_mod")),
                format!("(footprint \"{name}\" (version 20221018) (generator kicad))\n"),
            )
            .unwrap();
        }
        let entry = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "project")
            .unwrap();
        assert_eq!(entry.parts.len(), 2);
        assert!(entry.parts.iter().all(|part| part.id.is_empty()));
        assert_eq!(entry.parts[0].name, "GND");
        assert_eq!(entry.parts[1].name, "PAD2");

        let selected: Vec<LibraryPart> = entry
            .parts
            .iter()
            .filter(|part| matches!(part.name.as_str(), "GND" | "PAD2"))
            .cloned()
            .collect();
        remove_parts(&entry, &selected).unwrap();
        let text = fs::read_to_string(dir.join("project.kicad_sym")).unwrap();
        assert!(!text.contains("\"GND\""));
        assert!(!text.contains("\"PAD2\""));
        assert!(!dir.join("project.pretty").join("GND.kicad_mod").exists());
        assert!(
            !dir.join("project.pretty")
                .join("Pad2_Footprint.kicad_mod")
                .exists()
        );
        assert!(dir.join("project.pretty").join("Other.kicad_mod").exists());
        let fresh = scan(&[dir.to_string_lossy().to_string()])
            .into_iter()
            .find(|entry| entry.name == "project")
            .unwrap();
        // With no symbols left, the remaining footprint is listed on its own.
        assert_eq!(fresh.parts.len(), 1);
        assert_eq!(fresh.parts[0].name, "Other");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cadence_libraries_are_refused_cleanly() {
        let root = temp_root("cadence");
        let entry = LibraryEntry {
            key: "x".into(),
            name: "cap".into(),
            target: "cadence".into(),
            directory: root.clone(),
            exported_at: String::new(),
            parts: vec![LibraryPart {
                id: "C2040".into(),
                ..Default::default()
            }],
            failed_ids: vec![],
            has_manifest: false,
            files: vec![],
        };
        let error = remove_parts(&entry, &entry.parts.clone()).unwrap_err();
        assert!(error.to_string().to_lowercase().contains("cadence"));
        fs::remove_dir_all(root).unwrap();
    }
}
