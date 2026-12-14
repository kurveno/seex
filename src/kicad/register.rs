//! Registering an exported KiCad library in the user's KiCad configuration.
//!
//! KiCad finds libraries through its library tables (`sym-lib-table` and
//! `fp-lib-table`) and resolves their `${name}` prefix through the variables in
//! `kicad_common.json`. Without an entry there the exported files sit in a
//! folder KiCad never looks at, and adding the name, the file paths and the
//! variable by hand is the part users get wrong. After a KiCad export the
//! library is registered under its own name:
//!
//! * the variable `<name>` points at the export directory;
//! * `sym-lib-table` gets `<name>` → `${<name>}/<name>.kicad_sym`;
//! * `fp-lib-table` gets `<name>` → `${<name>}/<name>.pretty`.
//!
//! Those are the names the export already uses: the footprints' model paths
//! are `${<name>}/<name>.3dshapes/…` and the symbols' `Footprint` field is
//! `<name>:<footprint>`, so registering exactly this makes the whole chain
//! resolve.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Registers `library_name` (exported into `output_dir`) in the newest KiCad
/// settings directory found on this machine. Returns a short note saying what
/// was updated, or `None` when there is no KiCad configuration to update
/// (KiCad not installed / never run).
pub fn register_library(library_name: &str, output_dir: &Path) -> Option<String> {
    let name = library_name.trim();
    if name.is_empty() {
        return None;
    }
    let base = kicad_settings_base()?;
    let settings = latest_settings_dir_in(&base)?;
    register_in_dir(&settings, name, output_dir)
}

/// Updates the library tables and variables in `settings` (a versioned KiCad
/// configuration directory). Split from [`register_library`] so tests can run
/// it against a scratch directory.
pub fn register_in_dir(settings: &Path, name: &str, output_dir: &Path) -> Option<String> {
    let root = library_path(output_dir);
    let variable = name;
    let mut updated: Vec<&str> = Vec::new();

    if ensure_variable(&settings.join("kicad_common.json"), &variable, &root) {
        updated.push("environment variable");
    }
    let sym_file = output_dir.join(format!("{name}.kicad_sym"));
    if sym_file.exists() {
        let uri = format!("${{{variable}}}/{name}.kicad_sym");
        if upsert_library_entry(&settings.join("sym-lib-table"), "sym_lib_table", name, &uri) {
            updated.push("sym-lib-table");
        }
    }
    let pretty_dir = output_dir.join(format!("{name}.pretty"));
    if pretty_dir.is_dir() {
        let uri = format!("${{{variable}}}/{name}.pretty");
        if upsert_library_entry(&settings.join("fp-lib-table"), "fp_lib_table", name, &uri) {
            updated.push("fp-lib-table");
        }
    }

    if updated.is_empty() {
        return None;
    }
    Some(format!(
        "KiCad library registered: {name} → {root} ({})",
        updated.join(", ")
    ))
}

/// The directory KiCad keeps its per-user settings under (`<base>/<version>`).
fn kicad_settings_base() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|path| PathBuf::from(path).join("kicad"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|path| PathBuf::from(path).join("Library/Preferences/kicad"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".config")))
            .map(|path| path.join("kicad"))
    }
}

/// The newest versioned settings directory under `base` that KiCad has written
/// something to. Version directories only count when one of the files this
/// module edits (or their neighbours) is there already: a bare directory name
/// says little.
fn latest_settings_dir_in(base: &Path) -> Option<PathBuf> {
    let mut best: Option<((u32, u32), PathBuf)> = None;
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(version) = parse_version(&name) else {
            continue;
        };
        let touched = path.join("kicad_common.json").exists()
            || path.join("sym-lib-table").exists()
            || path.join("fp-lib-table").exists();
        if !touched {
            continue;
        }
        if best
            .as_ref()
            .map_or(true, |(current, _)| version > *current)
        {
            best = Some((version, path));
        }
    }
    best.map(|(_, path)| path)
}

fn parse_version(name: &str) -> Option<(u32, u32)> {
    let (major, minor) = name.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The library's directory the way KiCad wants it in a variable: forward
/// slashes, and no trailing slash.
fn library_path(output_dir: &Path) -> String {
    let text = output_dir.to_string_lossy().replace('\\', "/");
    text.trim_end_matches('/').to_string()
}

/// Sets `environment.vars[name] = path` in `kicad_common.json`. Returns whether
/// the file changed.
fn ensure_variable(common: &Path, name: &str, path: &str) -> bool {
    let mut document: Value = fs::read_to_string(common)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| Value::Object(Default::default()));
    let Some(root) = document.as_object_mut() else {
        return false;
    };
    let environment = root
        .entry("environment")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(environment) = environment.as_object_mut() else {
        return false;
    };
    let vars = environment
        .entry("vars")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(vars) = vars.as_object_mut() else {
        return false;
    };
    if vars.get(name).and_then(Value::as_str) == Some(path) {
        return false;
    }
    vars.insert(name.to_string(), Value::String(path.to_string()));
    match serde_json::to_string_pretty(&document) {
        Ok(text) => fs::write(common, text).is_ok(),
        Err(_) => false,
    }
}

/// Adds `<name>` → `<uri>` to a KiCad library table (`sym-lib-table` /
/// `fp-lib-table`), replacing the URI of an entry with that name in place.
/// Returns whether the file changed.
fn upsert_library_entry(table: &Path, table_kind: &str, name: &str, uri: &str) -> bool {
    let current =
        fs::read_to_string(table).unwrap_or_else(|_| format!("({table_kind}\n\t(version 7)\n)\n"));
    let Some(updated) = upsert_entry_text(&current, name, uri) else {
        return false;
    };
    fs::write(table, updated).is_ok()
}

/// The text work behind [`upsert_library_entry`], without the file. Returns
/// `None` when the table already carries that name with that URI (or its
/// content does not look like a library table at all).
fn upsert_entry_text(content: &str, name: &str, uri: &str) -> Option<String> {
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let entry = format!(
        "(lib (name \"{name}\") (type \"KiCad\") (uri \"{uri}\") (options \"\") (descr \"\"))"
    );
    let needle = format!("(name \"{name}\")");
    let lines: Vec<&str> = content.split(newline).collect();
    let mut replaced = false;
    let mut result: Vec<String> = Vec::with_capacity(lines.len() + 1);
    for line in lines {
        // KiCad writes one library per line; only a `(lib …)` line carrying this
        // name is the entry to replace, so a symbol or footprint with the same
        // text elsewhere is left alone.
        if !replaced && line.contains("(lib ") && line.contains(&needle) {
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            result.push(format!("{indent}{entry}"));
            replaced = true;
        } else {
            result.push(line.to_string());
        }
    }
    if replaced {
        let updated = result.join(newline);
        return (updated != content).then_some(updated);
    }

    // No entry yet: put the new one just before the table's closing paren.
    let close = result
        .iter()
        .rposition(|line| line.trim_end() == ")")
        .or_else(|| {
            result
                .iter()
                .rposition(|line| line.trim_end().ends_with(')') && !line.contains("(lib "))
        })?;
    result.insert(close, format!("\t{entry}"));
    Some(result.join(newline))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_dir(label: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "seex-kicad-register-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn adds_an_entry_to_an_empty_or_missing_table() {
        let empty = "(sym_lib_table\n\t(version 7)\n)\n";
        let updated = upsert_entry_text(empty, "showcase", "${showcase}/showcase.kicad_sym")
            .expect("entry added");
        assert!(updated.contains(
            "\t(lib (name \"showcase\") (type \"KiCad\") (uri \"${showcase}/showcase.kicad_sym\") (options \"\") (descr \"\"))"
        ));
        assert!(updated.trim_end().ends_with(')'));
    }

    #[test]
    fn replaces_only_the_matching_entrys_uri() {
        let table = "(fp_lib_table\n\
            \t(version 7)\n\
            \t(lib (name \"KiCad\") (type \"Table\") (uri \"kicad/fp-lib-table\") (options \"\") (descr \"\"))\n\
            \t(lib (name \"showcase\") (type \"KiCad\") (uri \"${old}/showcase.pretty\") (options \"\") (descr \"\"))\n\
            \t(lib (name \"other\") (type \"KiCad\") (uri \"${other}/other.pretty\") (options \"\") (descr \"\"))\n\
            )\n";
        let updated = upsert_entry_text(table, "showcase", "${showcase}/showcase.pretty").unwrap();
        assert!(updated.contains("(uri \"${showcase}/showcase.pretty\")"));
        assert!(!updated.contains("${old}"));
        assert!(
            updated
                .contains("(lib (name \"other\") (type \"KiCad\") (uri \"${other}/other.pretty\")")
        );
        // Same uri again: nothing to write.
        assert!(upsert_entry_text(&updated, "showcase", "${showcase}/showcase.pretty").is_none());
    }

    #[test]
    fn sets_the_environment_variable_and_keeps_the_rest_of_the_file() {
        let dir = scratch_dir("var");
        let common = dir.join("kicad_common.json");
        fs::write(
            &common,
            "{\n  \"api\": { \"enable_server\": false },\n  \"environment\": { \"vars\": { \"other\": \"D:/other\" } }\n}\n",
        )
        .unwrap();

        assert!(ensure_variable(&common, "showcase", "D:/libs/showcase"));
        let document: Value = serde_json::from_str(&fs::read_to_string(&common).unwrap()).unwrap();
        assert_eq!(
            document["environment"]["vars"]["showcase"],
            "D:/libs/showcase"
        );
        assert_eq!(document["environment"]["vars"]["other"], "D:/other");
        assert_eq!(document["api"]["enable_server"], false);

        assert!(!ensure_variable(&common, "showcase", "D:/libs/showcase"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn registers_the_variable_and_both_tables_in_a_settings_directory() {
        let settings = scratch_dir("settings");
        let output = scratch_dir("output");
        fs::write(settings.join("kicad_common.json"), "{}\n").unwrap();
        fs::write(
            settings.join("sym-lib-table"),
            "(sym_lib_table\n\t(version 7)\n)\n",
        )
        .unwrap();
        fs::write(
            settings.join("fp-lib-table"),
            "(fp_lib_table\n\t(version 7)\n)\n",
        )
        .unwrap();
        fs::write(output.join("showcase.kicad_sym"), "(kicad_symbol_lib)\n").unwrap();
        fs::create_dir_all(output.join("showcase.pretty")).unwrap();
        fs::write(output.join("showcase.pretty").join("x.kicad_mod"), "").unwrap();

        let note = register_in_dir(&settings, "showcase", &output).expect("registered");
        assert!(note.contains("sym-lib-table"));
        assert!(note.contains("fp-lib-table"));
        let root = library_path(&output);
        let common: Value =
            serde_json::from_str(&fs::read_to_string(settings.join("kicad_common.json")).unwrap())
                .unwrap();
        assert_eq!(common["environment"]["vars"]["showcase"], root);
        let sym = fs::read_to_string(settings.join("sym-lib-table")).unwrap();
        assert!(sym.contains("(uri \"${showcase}/showcase.kicad_sym\")"));
        let fp = fs::read_to_string(settings.join("fp-lib-table")).unwrap();
        assert!(fp.contains("(uri \"${showcase}/showcase.pretty\")"));

        // Already registered: a second run changes nothing.
        assert!(register_in_dir(&settings, "showcase", &output).is_none());
        fs::remove_dir_all(&settings).unwrap();
        fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn picks_the_newest_versioned_settings_directory() {
        let base = scratch_dir("base");
        fs::create_dir_all(base.join("8.0")).unwrap();
        fs::write(base.join("8.0").join("kicad_common.json"), "{}").unwrap();
        fs::create_dir_all(base.join("10.0")).unwrap();
        fs::write(base.join("10.0").join("kicad_common.json"), "{}").unwrap();
        fs::create_dir_all(base.join("colors")).unwrap();

        assert_eq!(latest_settings_dir_in(&base), Some(base.join("10.0")));
        fs::remove_dir_all(&base).unwrap();
    }
}
