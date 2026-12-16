//! Local library catalog: manifests written by exports, folder scanning, part
//! inspection and offline merging of seex-exported libraries.
//!
//! Everything here is plain Rust with no UI types so the catalog can be tested
//! without a window. The UI in `ui/pages/libraries.rs` is only a view over the
//! `LibraryEntry` values produced here.

use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MANIFEST_SUFFIX: &str = ".seex-library.json";

fn default_schema() -> u32 {
    1
}

/// The small index file seex writes next to a library it exports.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryManifest {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default)]
    pub seex: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub library_name: String,
    #[serde(default)]
    pub output_dir: String,
    #[serde(default)]
    pub exported_at: String,
    #[serde(default)]
    pub parts: Vec<String>,
    #[serde(default)]
    pub failed_ids: Vec<String>,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub success: usize,
    #[serde(default)]
    pub skipped: usize,
    #[serde(default)]
    pub failed: usize,
}

impl Default for LibraryManifest {
    fn default() -> Self {
        Self {
            schema: default_schema(),
            seex: String::new(),
            target: String::new(),
            library_name: String::new(),
            output_dir: String::new(),
            exported_at: String::new(),
            parts: Vec::new(),
            failed_ids: Vec::new(),
            total: 0,
            success: 0,
            skipped: 0,
            failed: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LibraryPart {
    pub id: String,
    pub name: String,
    pub description: String,
    pub failed: bool,
}

impl LibraryPart {
    /// Stable key for the UI's tick boxes. LCSC ids are enough when present;
    /// libraries without ids (plain KiCad/Altium libraries) are selected by
    /// their component name instead.
    pub fn key(&self) -> String {
        let id = self.id.trim();
        if id.is_empty() {
            format!("name:{}", self.name)
        } else {
            format!("id:{}", id.to_ascii_uppercase())
        }
    }
}

#[derive(Clone, Debug)]
pub struct LibraryEntry {
    /// Unique key for the UI (directory + library name).
    pub key: String,
    pub name: String,
    /// `altium`, `kicad` or `cadence`.
    pub target: String,
    pub directory: PathBuf,
    pub exported_at: String,
    pub parts: Vec<LibraryPart>,
    pub failed_ids: Vec<String>,
    pub has_manifest: bool,
    /// The files / folders that make up this library, for inspection and merge.
    pub files: Vec<PathBuf>,
}

impl LibraryEntry {
    pub fn part_ids(&self) -> Vec<String> {
        let mut ids = BTreeSet::new();
        for part in &self.parts {
            if !part.id.trim().is_empty() {
                ids.insert(part.id.trim().to_ascii_uppercase());
            }
        }
        ids.into_iter().collect()
    }
}

/// Shared state between the UI and a background library-folder scan.
#[derive(Clone, Debug, Default)]
pub struct ScanTask {
    pub running: bool,
    /// Incremented when a scan finishes so the UI can apply its result once.
    pub version: u64,
    pub folder: String,
    pub entries: Vec<LibraryEntry>,
}

/// Shared state between the UI and a background merge thread.
#[derive(Clone, Debug, Default)]
pub struct MergeTask {
    pub running: bool,
    /// Incremented when a task finishes so the UI can show its result once.
    pub version: u64,
    pub success: bool,
    pub message: String,
    pub out_dir: String,
}

fn normalize_target(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "kicad" => "kicad".to_string(),
        "cadence" => "cadence".to_string(),
        _ => "altium".to_string(),
    }
}

fn manifest_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim_matches('_').to_string();
    if stem.is_empty() {
        "library".to_string()
    } else {
        stem
    }
}

/// The manifest path for a library name inside `dir`.
pub fn manifest_path(dir: &Path, library_name: &str) -> PathBuf {
    dir.join(format!(
        "{}{}",
        manifest_stem(library_name),
        MANIFEST_SUFFIX
    ))
}

pub fn read_manifest(path: &Path) -> Option<LibraryManifest> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes a manifest file into `dir`.
pub fn write_manifest(dir: &Path, manifest: &LibraryManifest) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = manifest_path(dir, &manifest.library_name);
    let text = serde_json::to_string_pretty(manifest)
        .map_err(|error| AppError::Other(error.to_string()))?;
    fs::write(&path, text)?;
    Ok(path)
}

/// Parses the summary seex prints after an export into counts and failed IDs.
pub fn parse_export_result(result: &str) -> (usize, usize, usize, Vec<String>) {
    let number_after = |prefix: &str| -> Option<usize> {
        result.lines().find_map(|line| {
            let (_, rest) = line.split_once(prefix)?;
            rest.trim()
                .split(|ch: char| !ch.is_ascii_digit())
                .next()
                .and_then(|value| value.parse().ok())
        })
    };
    let success = number_after("Success:").unwrap_or(0);
    let skipped = number_after("Skipped:").unwrap_or(0);
    let failed = number_after("Failed:").unwrap_or(0);
    let failed_ids = result
        .lines()
        .find(|line| {
            let lower = line.trim().to_ascii_lowercase();
            lower.starts_with("failed ids:") || lower.starts_with("failed ids：")
        })
        .map(|line| crate::extract::extract_lcsc_ids(line))
        .unwrap_or_default();
    (success, skipped, failed, failed_ids)
}

/// Writes / updates the manifest of a finished export. `exported_ids` are the
/// ids this run asked for; with `replace` (a fresh Altium library) the old part
/// list is dropped, otherwise the previous parts are kept and the new ids added.
pub fn record_export_manifest(
    target: &str,
    library_name: &str,
    output_dir: &str,
    exported_ids: &[String],
    result: &str,
    replace: bool,
) -> Option<PathBuf> {
    let dir = Path::new(output_dir);
    if output_dir.trim().is_empty() || !dir.is_dir() {
        return None;
    }
    let name = library_name.trim();
    if name.is_empty() {
        return None;
    }
    let path = manifest_path(dir, name);
    let previous = read_manifest(&path);
    let (success, skipped, failed, failed_ids) = parse_export_result(result);

    let mut manifest = if replace {
        LibraryManifest::default()
    } else {
        previous
            .filter(|old| {
                old.target.eq_ignore_ascii_case(target)
                    && old.library_name.eq_ignore_ascii_case(name)
            })
            .unwrap_or_default()
    };
    manifest.schema = default_schema();
    manifest.seex = env!("CARGO_PKG_VERSION").to_string();
    manifest.target = normalize_target(target);
    manifest.library_name = name.to_string();
    manifest.output_dir = crate::monitor::normalize_path_string(&dir.to_string_lossy());
    manifest.exported_at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let mut parts: BTreeSet<String> = manifest
        .parts
        .iter()
        .filter(|id| !id.trim().is_empty())
        .map(|id| id.trim().to_ascii_uppercase())
        .collect();
    for id in exported_ids {
        let id = id.trim().to_ascii_uppercase();
        if !id.is_empty() {
            parts.insert(id);
        }
    }
    manifest.parts = parts.into_iter().collect();
    manifest.failed_ids = failed_ids;
    manifest.total = exported_ids.len();
    manifest.success = success;
    manifest.skipped = skipped;
    manifest.failed = failed;
    write_manifest(dir, &manifest).ok()
}

fn file_ext(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn is_kicad_item(path: &Path) -> bool {
    let ext = file_ext(path);
    match ext.as_str() {
        "kicad_sym" => path.is_file(),
        "pretty" | "3dshapes" => path.is_dir(),
        _ => false,
    }
}

fn is_altium_item(path: &Path) -> bool {
    matches!(file_ext(path).as_str(), "schlib" | "pcblib") && path.is_file()
}

fn is_cadence_item(path: &Path) -> bool {
    file_ext(path) == "olb" && path.is_file()
}

fn item_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_string()
}

fn list_entries(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map(|read| {
            read.filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    paths
}

fn copy_recursive(source: &Path, destination: &Path) -> Result<()> {
    if source.is_dir() {
        fs::create_dir_all(destination)?;
        for child in list_entries(source) {
            let name = child
                .file_name()
                .ok_or_else(|| AppError::Other("missing file name".into()))?;
            copy_recursive(&child, &destination.join(name))?;
        }
    } else {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, destination)?;
    }
    Ok(())
}

fn part_from_row(
    row: crate::library_tools::LibraryRow,
    failed_set: &BTreeSet<String>,
) -> LibraryPart {
    let mut id = row.id.trim().to_string();
    if id.is_empty() {
        for key in [
            "LCSC Part",
            "LCSC",
            "LCSC Part Number",
            "Supplier Part Number 1",
            "SEEX_COMPONENT_ID",
            "NPNP_COMPONENT_ID",
        ] {
            if let Some(value) = row.properties.get(key).filter(|v| !v.trim().is_empty()) {
                id = value.trim().to_string();
                break;
            }
        }
    }
    if id.is_empty() {
        if let Some(found) = crate::extract::extract_lcsc_ids(&row.name).first() {
            id = found.clone();
        }
    }
    let failed = failed_set.contains(&id.to_ascii_uppercase());
    LibraryPart {
        id,
        name: row.name,
        description: row.description,
        failed,
    }
}

fn inspect_parts(
    target: &str,
    files: &[PathBuf],
    manifest: Option<&LibraryManifest>,
) -> Vec<LibraryPart> {
    let failed_set: BTreeSet<String> = manifest
        .map(|m| {
            m.failed_ids
                .iter()
                .map(|id| id.trim().to_ascii_uppercase())
                .collect()
        })
        .unwrap_or_default();

    let mut parts: Vec<LibraryPart> = Vec::new();
    if target != "cadence" {
        let wanted = match target {
            "kicad" => "kicad_sym",
            _ => "schlib",
        };
        let source = files
            .iter()
            .find(|path| file_ext(path) == wanted)
            .or_else(|| {
                files
                    .iter()
                    .find(|path| matches!(file_ext(path).as_str(), "schlib" | "pcblib"))
            });
        if let Some(source) = source {
            if let Ok(inspection) = crate::library_tools::read_library(source) {
                for row in inspection.rows {
                    parts.push(part_from_row(row, &failed_set));
                }
            }
        }
    }

    // Altium footprints are named after the package, not the schematic
    // symbol, and are linked from the symbol's implementation records. Add
    // footprint-only library entries (for example leftovers from an older
    // removal) so they can be inspected and removed too.
    if target == "altium" {
        let schlibs: Vec<&PathBuf> = files
            .iter()
            .filter(|path| file_ext(path) == "schlib" && path.is_file())
            .collect();
        if !schlibs.is_empty() {
            let mut referenced: BTreeSet<String> = BTreeSet::new();
            for file in &schlibs {
                if let Ok(records) = crate::altium::merge::read_schlib_records(file) {
                    for record in records {
                        for name in crate::altium::merge::schlib_footprint_model_names(&record.data)
                        {
                            referenced.insert(name.trim().to_ascii_lowercase());
                        }
                    }
                }
            }
            for file in files {
                if file_ext(file) != "pcblib" || !file.is_file() {
                    continue;
                }
                let Ok(inspection) = crate::library_tools::read_library(file) else {
                    continue;
                };
                for row in inspection.rows {
                    let name = row.name.trim();
                    if name.is_empty()
                        || referenced.contains(&name.to_ascii_lowercase())
                        || parts
                            .iter()
                            .any(|part| part.name.eq_ignore_ascii_case(name))
                    {
                        continue;
                    }
                    parts.push(LibraryPart {
                        id: String::new(),
                        name: row.name,
                        description: row.description,
                        failed: false,
                    });
                }
            }
        }
    }

    // Footprint-only KiCad libraries (.pretty without a .kicad_sym) still get
    // a component list, one row per .kicad_mod, so they can be browsed and
    // edited like any other library.
    if parts.is_empty() && target == "kicad" {
        let mut mod_files: Vec<PathBuf> = Vec::new();
        for item in files {
            if file_ext(item) != "pretty" || !item.is_dir() {
                continue;
            }
            let Ok(read) = fs::read_dir(item) else {
                continue;
            };
            for child in read.flatten() {
                let path = child.path();
                if path.is_file() && file_ext(&path) == "kicad_mod" {
                    mod_files.push(path);
                }
            }
        }
        mod_files.sort();
        for path in mod_files {
            if let Ok(inspection) = crate::library_tools::read_library(&path) {
                for row in inspection.rows {
                    parts.push(part_from_row(row, &failed_set));
                }
            }
        }
    }

    if parts.is_empty() {
        if let Some(manifest) = manifest {
            for id in &manifest.parts {
                let id = id.trim().to_string();
                if id.is_empty() || parts.iter().any(|p| p.id.eq_ignore_ascii_case(&id)) {
                    continue;
                }
                let failed = failed_set.contains(&id.to_ascii_uppercase());
                parts.push(LibraryPart {
                    id,
                    name: String::new(),
                    description: String::new(),
                    failed,
                });
            }
            // Failed ids that are not in the parts list still deserve a row.
            for id in &failed_set {
                if !parts.iter().any(|p| p.id.eq_ignore_ascii_case(id)) {
                    parts.push(LibraryPart {
                        id: id.clone(),
                        name: String::new(),
                        description: String::new(),
                        failed: true,
                    });
                }
            }
        }
    }
    parts
}

fn entry_from_manifest(dir: &Path, manifest: LibraryManifest) -> LibraryEntry {
    let name = if manifest.library_name.trim().is_empty() {
        manifest.output_dir.trim().to_string()
    } else {
        manifest.library_name.trim().to_string()
    };
    let target = normalize_target(&manifest.target);
    let all = list_entries(dir);
    let mut files: Vec<PathBuf> = all
        .iter()
        .filter(|path| match target.as_str() {
            "kicad" => is_kicad_item(path),
            "cadence" => is_cadence_item(path),
            _ => is_altium_item(path),
        })
        .filter(|path| {
            item_stem(path).eq_ignore_ascii_case(&name)
                || item_stem(path)
                    .eq_ignore_ascii_case(&item_stem(Path::new(&manifest.library_name)))
        })
        .cloned()
        .collect();
    if files.is_empty() {
        files = all
            .iter()
            .filter(|path| match target.as_str() {
                "kicad" => is_kicad_item(path),
                "cadence" => is_cadence_item(path),
                _ => is_altium_item(path),
            })
            .cloned()
            .collect();
    }
    let parts = inspect_parts(&target, &files, Some(&manifest));
    let dir_text = crate::monitor::normalize_path_string(&dir.to_string_lossy());
    LibraryEntry {
        key: format!("{}::{}", dir_text, name.to_ascii_lowercase()),
        name,
        target,
        directory: dir.to_path_buf(),
        exported_at: manifest.exported_at.clone(),
        parts,
        failed_ids: manifest.failed_ids.clone(),
        has_manifest: true,
        files,
    }
}

/// Scans `roots` (up to three folder levels deep) for seex manifests and for
/// recognizable library files that predate manifests.
pub fn scan(roots: &[String]) -> Vec<LibraryEntry> {
    let mut entries: BTreeMap<String, LibraryEntry> = BTreeMap::new();
    let mut visited_dirs: BTreeSet<String> = BTreeSet::new();
    for root in roots {
        let root = root.trim();
        if root.is_empty() {
            continue;
        }
        let path = Path::new(root);
        if path.is_dir() {
            scan_dir(path, 0, &mut entries);
        }
    }
    // Drop entries whose key duplicates; map handles it. Sort by directory,
    // then name for a stable list.
    let mut list: Vec<LibraryEntry> = entries.into_values().collect();
    list.sort_by(|a, b| {
        a.directory
            .to_string_lossy()
            .to_lowercase()
            .cmp(&b.directory.to_string_lossy().to_lowercase())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let _ = &mut visited_dirs;
    list
}

fn scan_dir(dir: &Path, depth: usize, entries: &mut BTreeMap<String, LibraryEntry>) {
    let items = list_entries(dir);
    let mut manifest_names: BTreeSet<String> = BTreeSet::new();

    for item in &items {
        let file_name = item.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !file_name.ends_with(MANIFEST_SUFFIX) || !item.is_file() {
            continue;
        }
        let Some(manifest) = read_manifest(item) else {
            continue;
        };
        if manifest.library_name.trim().is_empty() {
            continue;
        }
        manifest_names.insert(manifest.library_name.trim().to_ascii_lowercase());
        let entry = entry_from_manifest(dir, manifest);
        entries.insert(entry.key.clone(), entry);
    }

    // Libraries that predate manifests: group recognized files by stem.
    let mut inferred: BTreeMap<(String, String), Vec<PathBuf>> = BTreeMap::new();
    for item in &items {
        if is_kicad_item(item) {
            let stem = item_stem(item);
            inferred
                .entry(("kicad".to_string(), stem.to_ascii_lowercase()))
                .or_default()
                .push(item.clone());
        } else if is_altium_item(item) {
            let stem = item_stem(item);
            inferred
                .entry(("altium".to_string(), stem.to_ascii_lowercase()))
                .or_default()
                .push(item.clone());
        } else if is_cadence_item(item) {
            let stem = item_stem(item);
            inferred
                .entry(("cadence".to_string(), stem.to_ascii_lowercase()))
                .or_default()
                .push(item.clone());
        }
    }
    for ((target, lower_name), mut files) in inferred {
        if manifest_names.contains(&lower_name) {
            continue;
        }
        files.sort();
        let name = files
            .iter()
            .map(|path| item_stem(path))
            .find(|stem| !stem.trim().is_empty())
            .unwrap_or_else(|| lower_name.clone());
        let parts = inspect_parts(&target, &files, None);
        let dir_text = crate::monitor::normalize_path_string(&dir.to_string_lossy());
        let key = format!("{}::{}", dir_text, name.to_ascii_lowercase());
        entries.insert(
            key.clone(),
            LibraryEntry {
                key,
                name,
                target,
                directory: dir.to_path_buf(),
                exported_at: String::new(),
                parts,
                failed_ids: Vec::new(),
                has_manifest: false,
                files,
            },
        );
    }

    if depth >= 3 {
        return;
    }
    for item in &items {
        if !item.is_dir() {
            continue;
        }
        let file_name = item.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name.starts_with('.')
            || matches!(
                file_ext(item).as_str(),
                "pretty" | "3dshapes" | "step" | "git"
            )
        {
            continue;
        }
        scan_dir(item, depth + 1, entries);
    }
}

pub fn valid_library_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && !name.chars().any(|ch| {
            ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        && name != "."
        && name != ".."
}

fn unique_stem(temp: &Path, base: &str, ext: &str) -> String {
    let mut stem = base.to_string();
    let mut suffix = 2usize;
    while temp.join(format!("{stem}.{ext}")).exists() {
        stem = format!("{base}_{suffix}");
        suffix += 1;
    }
    stem
}

/// Merges selected libraries of the same target into a new library named
/// `new_name` inside `out_dir`. Sources are left untouched; nothing is
/// overwritten.
pub fn merge_libraries(entries: &[LibraryEntry], new_name: &str, out_dir: &Path) -> Result<String> {
    if entries.len() < 2 {
        return Err(AppError::Other("select at least two libraries".into()));
    }
    let target = entries[0].target.clone();
    if entries.iter().any(|entry| entry.target != target) {
        return Err(AppError::Other(
            "only libraries of the same EDA target can be merged directly".into(),
        ));
    }
    if target == "cadence" {
        return Err(AppError::Other(
            "Cadence libraries cannot be merged offline yet".into(),
        ));
    }
    let new_name = new_name.trim();
    if !valid_library_name(new_name) {
        return Err(AppError::Other("invalid library name".into()));
    }
    if entries.iter().any(|entry| !entry.directory.is_dir()) {
        return Err(AppError::Other("a source library folder is missing".into()));
    }
    fs::create_dir_all(out_dir)?;
    let output_base = out_dir.join(new_name);
    let existing: Vec<String> = if target == "kicad" {
        vec![
            format!("{new_name}.kicad_sym"),
            format!("{new_name}.pretty"),
            format!("{new_name}.3dshapes"),
        ]
    } else {
        vec![format!("{new_name}.SchLib"), format!("{new_name}.PcbLib")]
    };
    for name in &existing {
        if out_dir.join(name).exists() {
            return Err(AppError::Other(format!(
                "output already exists: {}",
                out_dir.join(name).display()
            )));
        }
    }
    if manifest_path(out_dir, new_name).exists() {
        return Err(AppError::Other(format!(
            "output already exists: {}",
            manifest_path(out_dir, new_name).display()
        )));
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temp = std::env::temp_dir().join(format!(
        "seex-library-merge-{}-{}",
        std::process::id(),
        stamp
    ));
    fs::create_dir_all(&temp)?;
    let outcome = (|| -> Result<String> {
        for (index, entry) in entries.iter().enumerate() {
            if entry.files.is_empty() {
                return Err(AppError::Other(format!(
                    "no library files found for {}",
                    entry.name
                )));
            }
            match target.as_str() {
                "kicad" => {
                    let needs_rename = entry.files.iter().any(|item| {
                        item.file_name()
                            .map(|name| temp.join(name).exists())
                            .unwrap_or(false)
                    });
                    for item in &entry.files {
                        let old_stem = item_stem(item);
                        let extension = file_ext(item);
                        let stem = if needs_rename {
                            unique_stem(&temp, &format!("src{}_{old_stem}", index + 1), &extension)
                        } else {
                            old_stem.clone()
                        };
                        let destination = temp.join(format!("{stem}.{extension}"));
                        copy_recursive(item, &destination)?;
                        if needs_rename && extension == "pretty" {
                            if let Ok(children) = fs::read_dir(&destination) {
                                for child in children.flatten() {
                                    let path = child.path();
                                    if file_ext(&path) != "kicad_mod" {
                                        continue;
                                    }
                                    if let Ok(text) = fs::read_to_string(&path) {
                                        let updated = text
                                            .replace(
                                                &format!("${{{old_stem}}}/"),
                                                &format!("${{{stem}}}/"),
                                            )
                                            .replace(
                                                &format!("{old_stem}.3dshapes"),
                                                &format!("{stem}.3dshapes"),
                                            );
                                        if updated != text {
                                            let _ = fs::write(&path, updated);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                "altium" => {
                    for item in &entry.files {
                        let extension = item
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("SchLib");
                        let old_stem = item_stem(item);
                        let stem = if temp.join(format!("{old_stem}.{extension}")).exists() {
                            unique_stem(&temp, &format!("src{}_{old_stem}", index + 1), extension)
                        } else {
                            old_stem
                        };
                        let destination = temp.join(format!("{stem}.{extension}"));
                        fs::copy(item, destination)?;
                    }
                }
                _ => {}
            }
        }
        let summary = crate::library_tools::merge(&temp, &output_base)?;
        let mut manifest = LibraryManifest::default();
        manifest.seex = env!("CARGO_PKG_VERSION").to_string();
        manifest.target = target;
        manifest.library_name = new_name.to_string();
        manifest.output_dir = crate::monitor::normalize_path_string(&out_dir.to_string_lossy());
        manifest.exported_at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let mut parts = BTreeSet::new();
        for entry in entries {
            for id in entry.part_ids() {
                parts.insert(id);
            }
        }
        manifest.total = parts.len();
        manifest.success = parts.len();
        manifest.parts = parts.into_iter().collect();
        write_manifest(out_dir, &manifest)?;
        Ok(summary)
    })();
    let _ = fs::remove_dir_all(&temp);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "seex-libcatalog-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn export_result_counts_and_failed_ids_are_read() {
        let result = "Status: Success\nTarget: Altium\nElapsed: 1.20s\n\
            export Altium batch complete. Total: 7 | Skipped: 0 | Success: 6 | Failed: 1\n\
            Failed IDs: C16888";
        let (success, skipped, failed, failed_ids) = parse_export_result(result);
        assert_eq!((success, skipped, failed), (6, 0, 1));
        assert_eq!(failed_ids, vec!["C16888".to_string()]);
    }

    #[test]
    fn manifest_round_trips_and_replaces_or_unions_parts() {
        let root = temp_root("manifest");
        let ids = vec!["C2040".to_string(), "C428472".to_string()];
        let result = "Total: 2 | Skipped: 0 | Success: 2 | Failed: 0";
        let path =
            record_export_manifest("kicad", "lib", &root.to_string_lossy(), &ids, result, false)
                .expect("manifest written");
        assert_eq!(path, root.join("lib.seex-library.json"));
        let manifest = read_manifest(&path).unwrap();
        assert_eq!(manifest.target, "kicad");
        assert_eq!(manifest.library_name, "lib");
        assert_eq!(manifest.parts, ids);

        let more = vec!["C393939".to_string()];
        record_export_manifest(
            "kicad",
            "lib",
            &root.to_string_lossy(),
            &more,
            result,
            false,
        )
        .unwrap();
        let manifest = read_manifest(&path).unwrap();
        assert!(manifest.parts.contains(&"C393939".to_string()));
        assert!(manifest.parts.contains(&"C2040".to_string()));

        record_export_manifest("kicad", "lib", &root.to_string_lossy(), &more, result, true)
            .unwrap();
        let manifest = read_manifest(&path).unwrap();
        assert_eq!(manifest.parts, more);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_reads_manifests_and_infers_old_kicad_libraries() {
        let root = temp_root("scan");
        let lib_dir = root.join("out");
        fs::create_dir_all(&lib_dir).unwrap();
        let symbol = "(kicad_symbol_lib (version 20231120) (generator test)\n\
            (symbol \"Handmade\" (property \"LCSC\" \"C2040\") (property \"Description\" \"A part\")\n\
            (symbol \"Handmade_0_1\" (rectangle (start 0 0) (end 1 1)))))";
        fs::write(lib_dir.join("lib.kicad_sym"), symbol).unwrap();
        fs::create_dir_all(lib_dir.join("lib.pretty")).unwrap();
        record_export_manifest(
            "kicad",
            "lib",
            &lib_dir.to_string_lossy(),
            &["C2040".to_string()],
            "Total: 1 | Skipped: 0 | Success: 1 | Failed: 0",
            false,
        )
        .unwrap();

        let old_dir = root.join("old");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(old_dir.join("legacy.kicad_sym"), symbol).unwrap();

        let entries = scan(&[root.to_string_lossy().to_string()]);
        assert_eq!(entries.len(), 2, "one manifest lib and one inferred lib");
        let manifest_entry = entries
            .iter()
            .find(|entry| entry.directory == lib_dir)
            .unwrap();
        assert_eq!(manifest_entry.name, "lib");
        assert_eq!(manifest_entry.target, "kicad");
        assert_eq!(manifest_entry.parts.len(), 1);
        assert_eq!(manifest_entry.parts[0].id, "C2040");
        assert_eq!(manifest_entry.parts[0].description, "A part");
        let inferred = entries
            .iter()
            .find(|entry| entry.directory == old_dir)
            .unwrap();
        assert_eq!(inferred.name, "legacy");
        assert!(!inferred.has_manifest);
        assert_eq!(inferred.parts[0].id, "C2040");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn merging_two_kicad_libraries_creates_a_new_one_and_manifest() {
        let root = temp_root("merge");
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let symbol = |id: &str| {
            format!(
                "(kicad_symbol_lib (version 20231120) (generator test)\n\
                (symbol \"Part_{id}\" (property \"LCSC\" \"{id}\") (symbol \"Part_{id}_0_1\" (rectangle (start 0 0) (end 1 1)))))"
            )
        };
        fs::write(a.join("lib.kicad_sym"), symbol("C2040")).unwrap();
        fs::write(b.join("lib.kicad_sym"), symbol("C428472")).unwrap();
        record_export_manifest(
            "kicad",
            "lib",
            &a.to_string_lossy(),
            &["C2040".to_string()],
            "Total: 1 | Skipped: 0 | Success: 1 | Failed: 0",
            false,
        )
        .unwrap();
        record_export_manifest(
            "kicad",
            "lib",
            &b.to_string_lossy(),
            &["C428472".to_string()],
            "Total: 1 | Skipped: 0 | Success: 1 | Failed: 0",
            false,
        )
        .unwrap();

        let entries = scan(&[
            a.to_string_lossy().to_string(),
            b.to_string_lossy().to_string(),
        ]);
        assert_eq!(entries.len(), 2);
        let out = root.join("merged");
        merge_libraries(&entries, "combined", &out).unwrap();
        let merged = out.join("combined.kicad_sym");
        assert!(merged.exists());
        let report = crate::library_tools::inspect(&merged).unwrap();
        assert!(report.contains("C2040") && report.contains("C428472"));
        let manifest = read_manifest(&out.join("combined.seex-library.json")).unwrap();
        assert_eq!(
            manifest.parts,
            vec!["C2040".to_string(), "C428472".to_string()]
        );
        // the source libraries are untouched
        assert!(a.join("lib.kicad_sym").exists());
        assert!(b.join("lib.kicad_sym").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_different_target_or_existing_output_is_refused() {
        let root = temp_root("refuse");
        let a = root.join("a");
        fs::create_dir_all(&a).unwrap();
        let entry = |target: &str, name: &str| LibraryEntry {
            key: format!("{target}-{name}"),
            name: name.to_string(),
            target: target.to_string(),
            directory: a.clone(),
            exported_at: String::new(),
            parts: vec![],
            failed_ids: vec![],
            has_manifest: false,
            files: vec![],
        };
        let mixed = vec![entry("kicad", "a"), entry("altium", "b")];
        assert!(merge_libraries(&mixed, "new", &root).is_err());
        let same = vec![entry("kicad", "a"), entry("kicad", "b")];
        fs::write(root.join("new.kicad_sym"), "exists").unwrap();
        assert!(merge_libraries(&same, "new", &root).is_err());
        assert!(!valid_library_name("bad/name"));
        fs::remove_dir_all(root).unwrap();
    }
}
