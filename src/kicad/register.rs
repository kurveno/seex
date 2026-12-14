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
//!
//! Two things the tables make easy to get wrong:
//!
//! * KiCad treats library names and variable names **case-insensitively**, so
//!   registering `libs` next to an existing `Libs` would collide. A
//!   case-insensitive clash with something that points elsewhere is refused,
//!   with a note, before anything is written.
//! * The same export folder is often reused under a new library name. The old
//!   registration (`oldlib` → `${oldlib}/oldlib.kicad_sym`) then names files
//!   that are no longer there, and KiCad shows a library it cannot load. When
//!   registering a library in a folder, entries of *other* libraries that
//!   resolve into that folder and whose file is gone are removed from the
//!   tables, and a variable that pointed into the folder and is no longer used
//!   by any entry is removed with them. An old library whose files are still
//!   in the folder is left alone.
//!
//! Nothing is written when a file exists but cannot be read as what it is
//! supposed to be — the settings are never rebuilt from an empty document,
//! which would drop every other variable.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Registers `library_name` (exported into `output_dir`) in the newest KiCad
/// settings directory found on this machine. Returns a short note saying what
/// was updated (or why nothing was), or `None` when there is no KiCad
/// configuration to update (KiCad not installed / never run).
pub fn register_library(library_name: &str, output_dir: &Path) -> Option<String> {
    let name = library_name.trim();
    if name.is_empty() {
        return None;
    }
    let base = kicad_settings_base()?;
    let settings = latest_settings_dir_in(&base)?;
    register_in_dir(&settings, name, output_dir)
}

/// What happened (or would happen) to one file this module edits.
enum Change {
    Updated(String),
    Unchanged,
    /// A case-insensitive name clash, or a file that could not be read as what
    /// it should be; carries the sentence shown to the user.
    Refused(String),
}

/// Updates the library tables and variables in `settings` (a versioned KiCad
/// configuration directory). Split from [`register_library`] so tests can run
/// it against a scratch directory.
pub fn register_in_dir(settings: &Path, name: &str, output_dir: &Path) -> Option<String> {
    match try_register(settings, name, output_dir) {
        Ok(note) => note,
        Err(reason) => Some(format!(
            "KiCad library '{name}' not registered automatically: {reason}"
        )),
    }
}

fn try_register(settings: &Path, name: &str, output_dir: &Path) -> Result<Option<String>, String> {
    let root = library_path(output_dir);
    let common_path = settings.join("kicad_common.json");
    let sym_path = settings.join("sym-lib-table");
    let fp_path = settings.join("fp-lib-table");

    // Everything is planned in memory first: a refusal or a bad file must leave
    // all three files exactly as they were.
    let mut document = load_document(&common_path)?;
    let var_plan = {
        let vars = vars_of(&mut document, &common_path)?;
        plan_var_in_map(vars, name, &root)
    };
    if let VarPlan::Refused(reason) = var_plan {
        return Err(reason);
    }
    let vars_snapshot = vars_of(&mut document, &common_path)?.clone();

    let mut sym = TableText::load(&sym_path, "sym_lib_table")?;
    let mut fp = TableText::load(&fp_path, "fp_lib_table")?;
    let sym_before = sym.content.clone();
    let fp_before = fp.content.clone();

    // Remove registrations of other libraries that point into this folder with
    // a file that is not there any more (the folder was re-exported under a new
    // name). Entries whose files still exist are kept.
    let mut removed: Vec<String> = Vec::new();
    for table in [&mut sym, &mut fp] {
        let mut kept: Vec<String> = Vec::new();
        for line in table.lines() {
            if let Some((entry_name, uri)) = lib_entry(&line)
                && !entry_name.eq_ignore_ascii_case(name)
                && let Some(resolved) = resolve_uri(&uri, &vars_snapshot)
                && path_inside(&resolved, &root)
                && !Path::new(&resolved).exists()
            {
                if !removed
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(&entry_name))
                {
                    removed.push(entry_name);
                }
                continue;
            }
            kept.push(line);
        }
        table.set_lines(kept);
    }

    // A variable that pointed into this folder and is no longer named by any
    // table entry goes with the entry it served.
    let mut dropped_vars: Vec<String> = Vec::new();
    {
        let vars = vars_of(&mut document, &common_path)?;
        let referenced = |variable: &str| {
            let needle = format!("${{{variable}}}").to_ascii_lowercase();
            sym.content.to_ascii_lowercase().contains(&needle)
                || fp.content.to_ascii_lowercase().contains(&needle)
        };
        let stale: Vec<String> = vars
            .iter()
            .filter(|(key, value)| {
                !key.eq_ignore_ascii_case(name)
                    && value.as_str().is_some_and(|path| same_path(path, &root))
                    && !referenced(key)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in stale {
            vars.remove(&key);
            dropped_vars.push(key);
        }
    }

    // Plan our own entries against the tables as they are after the cleanup.
    let mut refused: Option<String> = None;
    let mut sym_new: Option<String> = None;
    let mut fp_new: Option<String> = None;
    if output_dir.join(format!("{name}.kicad_sym")).exists() {
        match plan_entry_text(&sym.content, name, &format!("${{{name}}}/{name}.kicad_sym")) {
            EntryPlan::Updated(text) | EntryPlan::Unchanged(text) => sym_new = Some(text),
            EntryPlan::Refused(reason) => refused = Some(format!("sym-lib-table: {reason}")),
        }
    }
    if output_dir.join(format!("{name}.pretty")).is_dir() {
        match plan_entry_text(&fp.content, name, &format!("${{{name}}}/{name}.pretty")) {
            EntryPlan::Updated(text) | EntryPlan::Unchanged(text) => fp_new = Some(text),
            EntryPlan::Refused(reason) => refused = Some(format!("fp-lib-table: {reason}")),
        }
    }
    if let Some(reason) = refused {
        return Err(reason);
    }

    let mut updated: Vec<&str> = Vec::new();
    let common_changed = matches!(var_plan, VarPlan::Updated) || !dropped_vars.is_empty();
    if common_changed {
        let text = serde_json::to_string_pretty(&document)
            .map_err(|_| format!("{} could not be rewritten", common_path.display()))?;
        fs::write(&common_path, text)
            .map_err(|_| format!("{} could not be written", common_path.display()))?;
        if matches!(var_plan, VarPlan::Updated) {
            updated.push("environment variable");
        }
    }
    let sym_text = sym_new.unwrap_or(sym.content);
    if sym_text != sym_before {
        fs::write(&sym_path, sym_text)
            .map_err(|_| format!("{} could not be written", sym_path.display()))?;
        updated.push("sym-lib-table");
    }
    let fp_text = fp_new.unwrap_or(fp.content);
    if fp_text != fp_before {
        fs::write(&fp_path, fp_text)
            .map_err(|_| format!("{} could not be written", fp_path.display()))?;
        updated.push("fp-lib-table");
    }

    if updated.is_empty() && removed.is_empty() && dropped_vars.is_empty() {
        return Ok(None);
    }
    let mut note = format!(
        "KiCad library registered: {name} → {root} ({})",
        if updated.is_empty() {
            "cleanup".to_string()
        } else {
            updated.join(", ")
        }
    );
    if !removed.is_empty() {
        note.push_str(&format!("; removed stale library {}", removed.join(", ")));
    }
    Ok(Some(note))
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
/// module reads (or their neighbours) is there already: a bare directory name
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

/// Whether two paths name the same directory for KiCad's purposes: Windows
/// paths compare without case, and `/` and `\` are the same separator.
fn same_path(a: &str, b: &str) -> bool {
    let clean = |value: &str| {
        value
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    };
    clean(a) == clean(b)
}

/// Whether `candidate` is `root` or lies inside it.
fn path_inside(candidate: &str, root: &str) -> bool {
    let candidate = candidate.replace('\\', "/").to_ascii_lowercase();
    let root = root
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    candidate == root
        || candidate
            .strip_prefix(&root)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Resolves a library-table URI that may start with `${variable}/…`.
fn resolve_uri(uri: &str, vars: &Map<String, Value>) -> Option<String> {
    let rest = match uri.strip_prefix("${") {
        Some(rest) => rest,
        None => return Some(uri.replace('\\', "/")),
    };
    let close = rest.find('}')?;
    let variable = &rest[..close];
    let suffix = &rest[close + 1..];
    let value = vars
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(variable))
        .and_then(|(_, value)| value.as_str())?;
    Some(format!(
        "{}{}",
        value.replace('\\', "/").trim_end_matches('/'),
        suffix
    ))
}

/// Reads `kicad_common.json` as a JSON document; a missing file is an empty
/// document, an unreadable or non-object one is an error (never rebuilt from
/// nothing).
fn load_document(common: &Path) -> Result<Value, String> {
    if !common.exists() {
        return Ok(Value::Object(Default::default()));
    }
    let text = fs::read_to_string(common).map_err(|_| {
        format!(
            "{} could not be read, so nothing was changed",
            common.display()
        )
    })?;
    let document: Value = serde_json::from_str(&text).map_err(|_| {
        format!(
            "{} could not be read as JSON, so nothing was changed",
            common.display()
        )
    })?;
    if !document.is_object() {
        return Err(format!(
            "{} is not a JSON object, so nothing was changed",
            common.display()
        ));
    }
    Ok(document)
}

/// The `environment.vars` object of a `kicad_common.json` document, created if
/// the document has none yet; an existing value of another type is an error.
fn vars_of<'a>(
    document: &'a mut Value,
    common: &Path,
) -> Result<&'a mut Map<String, Value>, String> {
    let root = document.as_object_mut().ok_or_else(|| {
        format!(
            "{} is not a JSON object, so nothing was changed",
            common.display()
        )
    })?;
    let environment = root
        .entry("environment")
        .or_insert_with(|| Value::Object(Default::default()));
    let environment = environment.as_object_mut().ok_or_else(|| {
        format!(
            "\"environment\" in {} is not an object, so nothing was changed",
            common.display()
        )
    })?;
    let vars = environment
        .entry("vars")
        .or_insert_with(|| Value::Object(Default::default()));
    vars.as_object_mut().ok_or_else(|| {
        format!(
            "\"environment.vars\" in {} is not an object, so nothing was changed",
            common.display()
        )
    })
}

enum VarPlan {
    Updated,
    Unchanged,
    Refused(String),
}

/// Plans `vars[name] = path`: an exact-name variable is updated in place, a
/// case-different one is a clash unless it already points at `path`.
fn plan_var_in_map(vars: &mut Map<String, Value>, name: &str, path: &str) -> VarPlan {
    // KiCad resolves variable names case-insensitively. An exact match is the
    // same variable (update its directory); a different case is somebody
    // else's variable unless it already points here.
    let existing = vars
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()));
    match existing {
        None => {
            vars.insert(name.to_string(), Value::String(path.to_string()));
            VarPlan::Updated
        }
        Some((key, value)) if key == name => {
            if value == path {
                return VarPlan::Unchanged;
            }
            vars.insert(name.to_string(), Value::String(path.to_string()));
            VarPlan::Updated
        }
        Some((key, value)) => {
            if same_path(&value, path) {
                return VarPlan::Unchanged;
            }
            VarPlan::Refused(format!(
                "KiCad already has an environment variable '{key}' → {value}, and variable names are case-insensitive; pick another library name or change that variable in KiCad"
            ))
        }
    }
}

/// One of the two library-table files, edited as lines so an entry can be
/// removed or inserted without reformatting the rest.
struct TableText {
    content: String,
    newline: &'static str,
}

impl TableText {
    fn load(table: &Path, table_kind: &str) -> Result<Self, String> {
        match fs::read_to_string(table) {
            Ok(text) => {
                if !text.trim_start().starts_with('(') {
                    return Err(format!(
                        "{} is not a KiCad library table, so nothing was changed",
                        table.display()
                    ));
                }
                let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
                Ok(Self {
                    content: text,
                    newline,
                })
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                content: format!("({table_kind}\n\t(version 7)\n)\n"),
                newline: "\n",
            }),
            Err(_) => Err(format!(
                "{} could not be read, so nothing was changed",
                table.display()
            )),
        }
    }

    fn lines(&self) -> Vec<String> {
        self.content
            .split(self.newline)
            .map(str::to_string)
            .collect()
    }

    fn set_lines(&mut self, lines: Vec<String>) {
        self.content = lines.join(self.newline);
    }
}

/// The `(name "…")` and `(uri "…")` of a `(lib …)` line.
fn lib_entry(line: &str) -> Option<(String, String)> {
    if !line.contains("(lib ") {
        return None;
    }
    let name = quoted_field(line, "(name ")?;
    let uri = quoted_field(line, "(uri ")?;
    Some((name, uri))
}

/// The first `"…"` value after `prefix` on a library-table line.
fn quoted_field(line: &str, prefix: &str) -> Option<String> {
    let start = line.find(prefix)? + prefix.len();
    let rest = &line[start..];
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Plans `environment.vars[name] = path` in `kicad_common.json`, returning the
/// rewritten document. Used by the tests; `try_register` works on the document
/// directly.
#[cfg(test)]
fn plan_variable(common: &Path, name: &str, path: &str) -> Change {
    let mut document = match load_document(common) {
        Ok(document) => document,
        Err(reason) => return Change::Refused(reason),
    };
    let plan = match vars_of(&mut document, common) {
        Ok(vars) => plan_var_in_map(vars, name, path),
        Err(reason) => return Change::Refused(reason),
    };
    match plan {
        VarPlan::Refused(reason) => Change::Refused(reason),
        VarPlan::Unchanged => Change::Unchanged,
        VarPlan::Updated => match serde_json::to_string_pretty(&document) {
            Ok(text) => Change::Updated(text),
            Err(_) => Change::Refused(format!("{} could not be rewritten", common.display())),
        },
    }
}

enum EntryPlan {
    /// The table with the new or updated entry.
    Updated(String),
    /// The table as it is: the library is already listed (whatever the case of
    /// the name) with this URI.
    Unchanged(String),
    Refused(String),
}

/// The text work behind a table upsert: adds `(lib … (name "name") … (uri
/// "uri"))`, replaces the URI of an exact-name entry, and refuses a
/// case-insensitive clash with an entry that points elsewhere.
fn plan_entry_text(content: &str, name: &str, uri: &str) -> EntryPlan {
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let entry = format!(
        "(lib (name \"{name}\") (type \"KiCad\") (uri \"{uri}\") (options \"\") (descr \"\"))"
    );
    let lines: Vec<&str> = content.split(newline).collect();

    let mut clash: Option<String> = None;
    for line in &lines {
        // KiCad writes one library per line; only a `(lib …)` line is an entry.
        if !line.contains("(lib ") {
            continue;
        }
        let Some(entry_name) = quoted_field(line, "(name ") else {
            continue;
        };
        if entry_name == name {
            let existing_uri = quoted_field(line, "(uri ").unwrap_or_default();
            if existing_uri == uri {
                return EntryPlan::Unchanged(content.to_string());
            }
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            let mut replaced: Vec<String> = Vec::with_capacity(lines.len());
            for candidate in &lines {
                if *candidate == *line {
                    replaced.push(format!("{indent}{entry}"));
                } else {
                    replaced.push(candidate.to_string());
                }
            }
            return EntryPlan::Updated(replaced.join(newline));
        }
        if entry_name.eq_ignore_ascii_case(name) {
            let existing_uri = quoted_field(line, "(uri ").unwrap_or_default();
            // Case-insensitive library names: a case-different entry is the same
            // library when it points at the same file (nothing to add), and
            // somebody else's library otherwise (refuse rather than clobber it).
            if existing_uri.eq_ignore_ascii_case(uri) {
                return EntryPlan::Unchanged(content.to_string());
            }
            clash = Some(format!(
                "KiCad already has a library '{entry_name}' (uri {existing_uri}), and library names are case-insensitive; pick another library name"
            ));
        }
    }
    if let Some(reason) = clash {
        return EntryPlan::Refused(reason);
    }

    // No entry yet: put the new one just before the table's closing paren.
    let mut result: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
    let close = result
        .iter()
        .rposition(|line| line.trim_end() == ")")
        .or_else(|| {
            result
                .iter()
                .rposition(|line| line.trim_end().ends_with(')'))
        });
    let Some(close) = close else {
        return EntryPlan::Refused("the table has no closing ')'".to_string());
    };
    result.insert(close, format!("\t{entry}"));
    EntryPlan::Updated(result.join(newline))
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

    fn sym_table(body: &str) -> String {
        format!("(sym_lib_table\n\t(version 7)\n{body})\n")
    }

    fn fp_table(body: &str) -> String {
        format!("(fp_lib_table\n\t(version 7)\n{body})\n")
    }

    fn write_library(output: &Path, name: &str) {
        fs::write(
            output.join(format!("{name}.kicad_sym")),
            "(kicad_symbol_lib)\n",
        )
        .unwrap();
        fs::create_dir_all(output.join(format!("{name}.pretty"))).unwrap();
        fs::write(
            output.join(format!("{name}.pretty")).join("x.kicad_mod"),
            "",
        )
        .unwrap();
    }

    fn table_names(content: &str) -> Vec<String> {
        content
            .lines()
            .filter(|line| line.contains("(lib "))
            .filter_map(|line| quoted_field(line, "(name "))
            .collect()
    }

    fn vars_of_file(settings: &Path) -> Map<String, Value> {
        let text = fs::read_to_string(settings.join("kicad_common.json")).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        doc["environment"]["vars"]
            .as_object()
            .cloned()
            .unwrap_or_default()
    }

    /// A settings directory with `bytes` already exported under `old_name` in
    /// `output`, registered by hand the way an earlier export would have.
    fn settings_with_previous_export(
        label: &str,
        old_name: &str,
        output: &Path,
        keep_files: bool,
    ) -> PathBuf {
        let settings = scratch_dir(label);
        let root = library_path(output);
        fs::write(
            settings.join("kicad_common.json"),
            format!(
                "{{\n  \"environment\": {{\n    \"vars\": {{\n      \"{old_name}\": \"{root}\"\n    }}\n  }}\n}}\n"
            ),
        )
        .unwrap();
        fs::write(
            settings.join("sym-lib-table"),
            sym_table(&format!(
                "\t(lib (name \"{old_name}\") (type \"KiCad\") (uri \"${{{old_name}}}/{old_name}.kicad_sym\") (options \"\") (descr \"\"))\n"
            )),
        )
        .unwrap();
        fs::write(
            settings.join("fp-lib-table"),
            fp_table(&format!(
                "\t(lib (name \"{old_name}\") (type \"KiCad\") (uri \"${{{old_name}}}/{old_name}.pretty\") (options \"\") (descr \"\"))\n"
            )),
        )
        .unwrap();
        if keep_files {
            write_library(output, old_name);
        }
        settings
    }

    #[test]
    fn adds_an_entry_to_an_empty_or_missing_table() {
        let empty = "(sym_lib_table\n\t(version 7)\n)\n";
        let EntryPlan::Updated(updated) =
            plan_entry_text(empty, "showcase", "${showcase}/showcase.kicad_sym")
        else {
            panic!("entry added");
        };
        assert!(updated.contains(
            "\t(lib (name \"showcase\") (type \"KiCad\") (uri \"${showcase}/showcase.kicad_sym\") (options \"\") (descr \"\"))"
        ));
        assert!(updated.trim_end().ends_with(')'));

        // A table file that does not exist yet is created with a skeleton.
        let dir = scratch_dir("missing-table");
        let table = TableText::load(&dir.join("sym-lib-table"), "sym_lib_table").unwrap();
        assert!(table.content.starts_with("(sym_lib_table"));
        let EntryPlan::Updated(created) =
            plan_entry_text(&table.content, "demo", "${demo}/demo.kicad_sym")
        else {
            panic!("entry added");
        };
        assert!(created.contains("(name \"demo\")"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replaces_only_the_matching_entrys_uri() {
        let table = fp_table(
            "\t(lib (name \"KiCad\") (type \"Table\") (uri \"kicad/fp-lib-table\") (options \"\") (descr \"\"))\n\
             \t(lib (name \"showcase\") (type \"KiCad\") (uri \"${old}/showcase.pretty\") (options \"\") (descr \"\"))\n\
             \t(lib (name \"other\") (type \"KiCad\") (uri \"${other}/other.pretty\") (options \"\") (descr \"\"))\n",
        );
        let EntryPlan::Updated(updated) =
            plan_entry_text(&table, "showcase", "${showcase}/showcase.pretty")
        else {
            panic!("updated");
        };
        assert!(updated.contains("(uri \"${showcase}/showcase.pretty\")"));
        assert!(!updated.contains("${old}"));
        assert!(
            updated
                .contains("(lib (name \"other\") (type \"KiCad\") (uri \"${other}/other.pretty\")")
        );
        // Same uri again: nothing to write.
        assert!(matches!(
            plan_entry_text(&updated, "showcase", "${showcase}/showcase.pretty"),
            EntryPlan::Unchanged(_)
        ));
    }

    #[test]
    fn a_case_clash_with_another_library_is_refused() {
        // `libs` next to an existing `Libs` pointing elsewhere: KiCad library
        // names are case-insensitive, so this must not be added as a second
        // entry and must not touch the existing one.
        let other = sym_table(
            "\t(lib (name \"Libs\") (type \"KiCad\") (uri \"D:/Projects/YBLINK/Libs.kicad_sym\") (options \"\") (descr \"\"))\n",
        );
        match plan_entry_text(&other, "libs", "${libs}/libs.kicad_sym") {
            EntryPlan::Refused(reason) => {
                assert!(reason.contains("Libs"), "{reason}");
                assert!(reason.contains("case-insensitive"), "{reason}");
            }
            _ => panic!("the clash must be refused"),
        }
        // A case-different entry that already points at the same file (`${name}`
        // variable, file name differing only in case) is the same library:
        // nothing to add.
        let same = sym_table(
            "\t(lib (name \"Libs\") (type \"KiCad\") (uri \"${Libs}/Libs.kicad_sym\") (options \"\") (descr \"\"))\n",
        );
        assert!(matches!(
            plan_entry_text(&same, "libs", "${libs}/libs.kicad_sym"),
            EntryPlan::Unchanged(_)
        ));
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

        let Change::Updated(text) = plan_variable(&common, "showcase", "D:/libs/showcase") else {
            panic!("updated");
        };
        fs::write(&common, text).unwrap();
        let document: Value = serde_json::from_str(&fs::read_to_string(&common).unwrap()).unwrap();
        assert_eq!(
            document["environment"]["vars"]["showcase"],
            "D:/libs/showcase"
        );
        assert_eq!(document["environment"]["vars"]["other"], "D:/other");
        assert_eq!(document["api"]["enable_server"], false);

        assert!(matches!(
            plan_variable(&common, "showcase", "D:/libs/showcase"),
            Change::Unchanged
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_case_clash_on_the_variable_is_refused() {
        let dir = scratch_dir("var-clash");
        let common = dir.join("kicad_common.json");
        let original = "{\n  \"environment\": {\n    \"vars\": {\n      \"Libs\": \"D:/Projects/YBLINK/Libs\"\n    }\n  }\n}\n";
        fs::write(&common, original).unwrap();

        match plan_variable(&common, "libs", "C:/Users/Admin/Desktop/kicad_path_test") {
            Change::Refused(reason) => {
                assert!(reason.contains("Libs"), "{reason}");
                assert!(reason.contains("case-insensitive"), "{reason}");
            }
            _ => panic!("the clash must be refused"),
        }
        // The file on disk was not touched by planning.
        assert_eq!(fs::read_to_string(&common).unwrap(), original);

        // Same directory in another case: KiCad resolves it, nothing to add.
        assert!(matches!(
            plan_variable(&common, "libs", "d:/projects/yblink/libs"),
            Change::Unchanged
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unreadable_settings_file_is_left_alone() {
        let dir = scratch_dir("bad-common");
        let common = dir.join("kicad_common.json");
        fs::write(&common, "this is not json").unwrap();
        assert!(matches!(
            plan_variable(&common, "showcase", "D:/libs/showcase"),
            Change::Refused(_)
        ));
        assert_eq!(fs::read_to_string(&common).unwrap(), "this is not json");

        let output = scratch_dir("bad-common-out");
        write_library(&output, "x");
        let dir2 = scratch_dir("bad-table");
        fs::write(dir2.join("kicad_common.json"), "{}\n").unwrap();
        fs::write(dir2.join("sym-lib-table"), "garbage").unwrap();
        let note = register_in_dir(&dir2, "x", &output).expect("note");
        assert!(note.contains("not registered"), "{note}");
        assert_eq!(
            fs::read_to_string(dir2.join("sym-lib-table")).unwrap(),
            "garbage"
        );
        assert_eq!(
            fs::read_to_string(dir2.join("kicad_common.json")).unwrap(),
            "{}\n"
        );
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&dir2).unwrap();
        fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn registers_the_variable_and_both_tables_in_a_settings_directory() {
        let settings = scratch_dir("settings");
        let output = scratch_dir("output");
        fs::write(settings.join("kicad_common.json"), "{}\n").unwrap();
        fs::write(settings.join("sym-lib-table"), sym_table("")).unwrap();
        fs::write(settings.join("fp-lib-table"), fp_table("")).unwrap();
        write_library(&output, "showcase");

        let note = register_in_dir(&settings, "showcase", &output).expect("registered");
        assert!(note.contains("sym-lib-table"));
        assert!(note.contains("fp-lib-table"));
        let vars = vars_of_file(&settings);
        assert_eq!(vars["showcase"], library_path(&output));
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
    fn a_clash_leaves_every_file_untouched() {
        // Existing `Libs` library and variable, exporting a library called
        // `libs`. Registering must refuse and write nothing — neither the
        // variable, nor either table.
        let settings = scratch_dir("clash-settings");
        let output = scratch_dir("clash-output");
        let common = "{\n  \"environment\": {\n    \"vars\": {\n      \"Libs\": \"D:/Projects/YBLINK/Libs\"\n    }\n  }\n}\n";
        let sym = sym_table(
            "\t(lib (name \"Libs\") (type \"KiCad\") (uri \"${Libs}/Libs.kicad_sym\") (options \"\") (descr \"\"))\n",
        );
        let fp = fp_table(
            "\t(lib (name \"Libs\") (type \"KiCad\") (uri \"${Libs}/Libs.pretty\") (options \"\") (descr \"\"))\n",
        );
        fs::write(settings.join("kicad_common.json"), common).unwrap();
        fs::write(settings.join("sym-lib-table"), &sym).unwrap();
        fs::write(settings.join("fp-lib-table"), &fp).unwrap();
        write_library(&output, "libs");

        let note = register_in_dir(&settings, "libs", &output).expect("note");
        assert!(note.contains("not registered"), "{note}");
        assert_eq!(
            fs::read_to_string(settings.join("kicad_common.json")).unwrap(),
            common
        );
        assert_eq!(
            fs::read_to_string(settings.join("sym-lib-table")).unwrap(),
            sym
        );
        assert_eq!(
            fs::read_to_string(settings.join("fp-lib-table")).unwrap(),
            fp
        );

        fs::remove_dir_all(&settings).unwrap();
        fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn a_table_conflict_alone_keeps_the_whole_settings_directory_untouched() {
        // No variable clash, only an existing `Libs` library entry pointing
        // elsewhere: the variable must not be written either.
        let settings = scratch_dir("table-clash-settings");
        let output = scratch_dir("table-clash-output");
        let common = "{}\n";
        let sym = sym_table(
            "\t(lib (name \"Libs\") (type \"KiCad\") (uri \"D:/other/Libs.kicad_sym\") (options \"\") (descr \"\"))\n",
        );
        fs::write(settings.join("kicad_common.json"), common).unwrap();
        fs::write(settings.join("sym-lib-table"), &sym).unwrap();
        write_library(&output, "libs");

        let note = register_in_dir(&settings, "libs", &output).expect("note");
        assert!(note.contains("not registered"), "{note}");
        assert_eq!(
            fs::read_to_string(settings.join("kicad_common.json")).unwrap(),
            common
        );
        assert_eq!(
            fs::read_to_string(settings.join("sym-lib-table")).unwrap(),
            sym
        );

        fs::remove_dir_all(&settings).unwrap();
        fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn a_previous_library_in_the_same_folder_is_removed_when_its_files_are_gone() {
        // The folder already held an export of `mylib`; it is re-exported as
        // `new_lib`, so mylib's files are gone. Its entries and the `mylib`
        // variable must go, or KiCad lists a library it cannot load.
        let output = scratch_dir("reused-output");
        let settings = settings_with_previous_export("reused-settings", "mylib", &output, false);
        write_library(&output, "new_lib");

        let note = register_in_dir(&settings, "new_lib", &output).expect("note");
        assert!(note.contains("removed stale library mylib"), "{note}");

        let vars = vars_of_file(&settings);
        assert_eq!(vars.len(), 1, "{vars:?}");
        assert_eq!(vars["new_lib"], library_path(&output));
        let sym = fs::read_to_string(settings.join("sym-lib-table")).unwrap();
        assert_eq!(table_names(&sym), vec!["new_lib"]);
        let fp = fs::read_to_string(settings.join("fp-lib-table")).unwrap();
        assert_eq!(table_names(&fp), vec!["new_lib"]);

        fs::remove_dir_all(&settings).unwrap();
        fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn a_previous_library_whose_files_are_still_there_is_kept() {
        let output = scratch_dir("kept-output");
        let settings = settings_with_previous_export("kept-settings", "mylib", &output, true);
        write_library(&output, "new_lib");

        let note = register_in_dir(&settings, "new_lib", &output).expect("note");
        assert!(!note.contains("removed stale"), "{note}");

        let vars = vars_of_file(&settings);
        assert!(vars.contains_key("mylib"), "{vars:?}");
        assert!(vars.contains_key("new_lib"), "{vars:?}");
        let sym = fs::read_to_string(settings.join("sym-lib-table")).unwrap();
        assert_eq!(table_names(&sym), vec!["mylib", "new_lib"]);
        fs::remove_dir_all(&settings).unwrap();
        fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn a_stale_entry_for_another_folder_is_left_alone() {
        // A broken entry that points outside our export folder is none of this
        // registration's business.
        let output = scratch_dir("other-output");
        write_library(&output, "new_lib");
        let settings = scratch_dir("other-settings");
        fs::write(settings.join("kicad_common.json"), "{}\n").unwrap();
        let sym = sym_table(
            "\t(lib (name \"other\") (type \"KiCad\") (uri \"D:/somewhere/other.kicad_sym\") (options \"\") (descr \"\"))\n",
        );
        fs::write(settings.join("sym-lib-table"), &sym).unwrap();
        fs::write(settings.join("fp-lib-table"), fp_table("")).unwrap();

        register_in_dir(&settings, "new_lib", &output).expect("note");
        let sym_after = fs::read_to_string(settings.join("sym-lib-table")).unwrap();
        assert_eq!(table_names(&sym_after), vec!["other", "new_lib"]);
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
