//! Drives the locally installed Cadence tools to turn SeEx's generated sources into
//! final library files, without opening any Cadence window:
//!
//! * Capture Library XML -> `.olb` through Cadence's own `tclsh.exe` with
//!   `orDb_Dll_Tcl64.dll` loaded (the `XMATIC_XML2OLB` command Capture itself uses);
//! * footprint SKILL scripts -> `.dra` / `.psm` / `.pad` through
//!   `allegro.exe -nographic -s <script> <new>.dra`.
//!
//! Both were verified on SPB 25.1 (OrCAD X / Allegro X).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{AppError, Result};

const TCL_TIMEOUT: Duration = Duration::from_secs(300);
const ALLEGRO_TIMEOUT: Duration = Duration::from_secs(300);
/// Library file name used inside the work folder (XMATIC upper-cases it on Windows).
const WORK_OLB: &str = "seex_lib.olb";

/// A Cadence SPB installation (the folder containing `tools/bin`).
#[derive(Debug, Clone)]
pub struct CadenceTools {
    pub root: PathBuf,
    tclsh: PathBuf,
    allegro: PathBuf,
    ordb_dll: PathBuf,
    product: Option<String>,
}

impl CadenceTools {
    /// Find Cadence: the configured folder, then `CDSROOT`, then `<drive>:\Cadence\SPB_*`.
    pub fn locate(configured: Option<&Path>, product: Option<&str>) -> Result<Self> {
        // A folder the user set is used as given (or the newest SPB_* inside it):
        // falling back to another install would hide a typo and silently run a
        // different Cadence release.
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(path) = configured {
            candidates.push(path.to_path_buf());
            candidates.extend(spb_releases_in(path));
        } else {
            if let Some(root) = std::env::var_os("CDSROOT") {
                candidates.push(PathBuf::from(root));
            }
            candidates.extend(default_install_candidates());
        }

        let root = candidates
            .iter()
            .find(|root| is_cadence_root(root))
            .cloned()
            .ok_or_else(|| {
                AppError::Other(match configured {
                    Some(path) => format!(
                        "Cadence tools not found in {} (expected tools/bin/tclsh.exe, allegro.exe and orDb_Dll_Tcl64.dll)",
                        path.display()
                    ),
                    None => "Cadence SPB installation not found; set the Cadence folder (e.g. D:\\Cadence\\SPB_25.1)"
                        .to_string(),
                })
            })?;

        let bin = root.join("tools").join("bin");
        let product = product
            .map(str::trim)
            .filter(|product| !product.is_empty())
            .map(str::to_string)
            .or_else(detect_allegro_product);
        Ok(Self {
            tclsh: bin.join(exe("tclsh")),
            allegro: bin.join(exe("allegro")),
            ordb_dll: bin.join("orDb_Dll_Tcl64.dll"),
            root,
            product,
        })
    }

    pub fn product(&self) -> Option<&str> {
        self.product.as_deref()
    }

    fn bin_dir(&self) -> PathBuf {
        self.root.join("tools").join("bin")
    }

    fn olb_xsd(&self) -> PathBuf {
        self.root
            .join("tools")
            .join("capture")
            .join("tclscripts")
            .join("capDB")
            .join("olb.xsd")
    }

    /// Package names stored in an `.olb`; `tag` keeps the files of separate calls apart.
    pub fn list_library_parts(&self, olb: &Path, work: &Path, tag: &str) -> Result<Vec<String>> {
        Ok(package_names(&self.library_xml(olb, work, tag)?))
    }

    /// (package name, PCB Footprint) of every part in an `.olb`.
    pub fn list_library_footprints(
        &self,
        olb: &Path,
        work: &Path,
        tag: &str,
    ) -> Result<Vec<(String, String)>> {
        Ok(package_footprints(&self.library_xml(olb, work, tag)?))
    }

    /// Several `.olb` files as Capture Library XML, in the order given, read in one
    /// Cadence session: starting `tclsh` and loading the database costs about two
    /// seconds each time, whatever the size of the library.
    pub fn libraries_xml(&self, olbs: &[PathBuf], work: &Path, tag: &str) -> Result<Vec<String>> {
        if olbs.is_empty() {
            return Ok(Vec::new());
        }
        let xml_of = |index: usize| work.join(format!("{tag}{index}_library.xml"));
        let body: Vec<String> = olbs
            .iter()
            .enumerate()
            .map(|(index, olb)| {
                format!(
                    "XMATIC_OLB2XML {} {} {} {}",
                    tcl_path(olb),
                    tcl_path(&xml_of(index)),
                    tcl_path(&self.olb_xsd()),
                    tcl_path(&work.join(format!("{tag}{index}_library.log")))
                )
            })
            .collect();
        self.run_dbo_script(work, &format!("list_{tag}"), &body.join("\n"))?;
        olbs.iter()
            .enumerate()
            .map(|(index, olb)| {
                let bytes = fs::read(xml_of(index)).map_err(|err| {
                    AppError::Other(format!("could not read parts of {}: {err}", olb.display()))
                })?;
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            })
            .collect()
    }

    /// The whole `.olb` as Capture Library XML.
    fn library_xml(&self, olb: &Path, work: &Path, tag: &str) -> Result<String> {
        let xml = work.join(format!("{tag}_library.xml"));
        let body = format!(
            "XMATIC_OLB2XML {} {} {} {}",
            tcl_path(olb),
            tcl_path(&xml),
            tcl_path(&self.olb_xsd()),
            tcl_path(&work.join(format!("{tag}_library.log")))
        );
        self.run_dbo_script(work, &format!("list_{tag}"), &body)?;
        let bytes = fs::read(&xml).map_err(|err| {
            AppError::Other(format!("could not read parts of {}: {err}", olb.display()))
        })?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Convert `xml` into `final_olb`, adding to (and replacing same-named parts in)
    /// the existing library when there is one. The merge runs on a copy in `work` and
    /// is only written back when every part the library had before is still there and
    /// unchanged, and every new part is in it; Cadence's backup and log files stay in
    /// `work`.
    pub fn xml_to_olb(&self, xml: &Path, final_olb: &Path, work: &Path) -> Result<()> {
        self.xml_to_olb_from(xml, final_olb, work, None).map(|_| ())
    }

    /// As [`Self::xml_to_olb`]. `library_xml` is the existing library as Capture
    /// Library XML when the caller has just read it (see [`Self::libraries_xml`]),
    /// which saves reading it again. Returns the merged library as Capture Library
    /// XML, as read back for the check.
    pub fn xml_to_olb_from(
        &self,
        xml: &Path,
        final_olb: &Path,
        work: &Path,
        library_xml: Option<String>,
    ) -> Result<String> {
        let work_olb = work.join(WORK_OLB);
        let append = final_olb.exists();
        let new_parts = package_names(&fs::read_to_string(xml)?);
        let mut before = None;
        if append {
            fs::copy(final_olb, &work_olb)?;
            let existing = match library_xml {
                Some(existing) => existing,
                None => self.library_xml(&work_olb, work, "before")?,
            };
            // Keep the library's own default fonts and page settings; the merge would
            // otherwise apply ours to the whole library.
            let parts = fs::read_to_string(xml)?;
            fs::write(xml, adopt_library_defaults(&parts, &existing))?;
            before = Some(existing);
        }
        // Convert, then read the result back for the check below, in one Cadence
        // session. A failed conversion is reported from its log, so the read-back
        // must not end the script first.
        let log = work.join("xml2olb.log");
        let after_xml = work.join("after_library.xml");
        let body = format!(
            "XMATIC_XML2OLB {} {} {} {} {{}}\ncatch {{XMATIC_OLB2XML {} {} {} {}}}",
            tcl_path(xml),
            tcl_path(&work_olb),
            u8::from(append),
            tcl_path(&log),
            tcl_path(&work_olb),
            tcl_path(&after_xml),
            tcl_path(&self.olb_xsd()),
            tcl_path(&work.join("after_library.log"))
        );
        self.run_dbo_script(work, "xml2olb", &body)?;

        let log_text = fs::read_to_string(&log).unwrap_or_default();
        if let Some(line) = log_text.lines().find(|line| line.contains("ERROR")) {
            return Err(AppError::Other(format!(
                "Capture library conversion failed: {}",
                line.trim()
            )));
        }
        let produced = find_case_insensitive(work, WORK_OLB).ok_or_else(|| {
            AppError::Other("Capture library conversion produced no .olb".to_string())
        })?;
        let after = fs::read(&after_xml).map_err(|err| {
            AppError::Other(format!(
                "could not read back the converted library {}: {err}",
                final_olb.display()
            ))
        })?;
        let after = String::from_utf8_lossy(&after).into_owned();
        let problems = merge_problems(before.as_deref(), &after, &new_parts);
        if !problems.is_empty() {
            return Err(AppError::Other(format!(
                "Capture library merge check failed, {} left unchanged: {}",
                final_olb.display(),
                problems.join("; ")
            )));
        }
        if let Some(dir) = final_olb.parent() {
            fs::create_dir_all(dir)?;
        }
        replace_file(&produced, final_olb)?;
        Ok(after)
    }

    /// Run a Tcl body after loading Cadence's DBO extension; fails unless it completes.
    fn run_dbo_script(&self, work: &Path, name: &str, body: &str) -> Result<()> {
        let status = work.join(format!("{name}.status"));
        let script = work.join(format!("{name}.tcl"));
        let text = format!(
            "set seexStatus [open {status} w]\n\
             if {{[catch {{\n\
             load {dll} DboTclWriteBasic\n\
             DboTclHelper_sCreateSession\n\
             {body}\n\
             }} seexErr]}} {{\n\
             puts $seexStatus \"ERROR $seexErr\"\n\
             }} else {{\n\
             puts $seexStatus OK\n\
             }}\n\
             close $seexStatus\n\
             exit\n",
            status = tcl_path(&status),
            dll = tcl_path(&self.ordb_dll),
        );
        fs::write(&script, text)?;

        let mut command = Command::new(&self.tclsh);
        command.arg(&script).current_dir(work);
        self.add_bin_to_path(&mut command);
        run_hidden(command, TCL_TIMEOUT, "tclsh")?;

        let result = fs::read_to_string(&status).unwrap_or_default();
        let result = result.trim();
        if result == "OK" {
            Ok(())
        } else if result.is_empty() {
            Err(AppError::Other(format!(
                "Cadence tclsh did not finish {name}"
            )))
        } else {
            Err(AppError::Other(format!("Cadence tclsh {name}: {result}")))
        }
    }

    /// Build one footprint with Allegro (no window). Returns the folder holding the
    /// produced `.dra`, `.psm` and `.pad` files, and the script's review notes
    /// (padstack layer checks).
    pub fn build_footprint(
        &self,
        name: &str,
        script: &str,
        work: &Path,
    ) -> Result<(PathBuf, Vec<String>)> {
        self.build_footprint_from(name, script, work, None)
    }

    /// As [`Self::build_footprint`], but starting from `template` (the bytes of an
    /// empty `.dra`) instead of a new drawing. Drawing settings that have no SKILL
    /// interface and cannot be set without a window, such as "Auto create place
    /// bound", come from the template.
    pub fn build_footprint_from(
        &self,
        name: &str,
        script: &str,
        work: &Path,
        template: Option<&[u8]>,
    ) -> Result<(PathBuf, Vec<String>)> {
        let dir = work.join("footprints").join(name);
        fs::create_dir_all(&dir)?;
        if let Some(bytes) = template {
            fs::write(dir.join(format!("{name}.dra")), bytes)?;
        }
        let il = dir.join(format!("{name}.il"));
        fs::write(&il, script)?;
        let scr = dir.join("run.scr");
        fs::write(
            &scr,
            format!(
                "skill changeWorkingDir(\"{dir}\")\nskill load(\"{il}\")\nskill seex_finish_batch(\"{name}\")\nexit\n",
                dir = skill_path(&dir),
                il = skill_path(&il),
            ),
        )?;

        let mut command = Command::new(&self.allegro);
        if let Some(product) = &self.product {
            command.arg("-product").arg(product);
        }
        command
            .arg("-nographic")
            .arg("-s")
            .arg(&scr)
            .arg(dir.join(format!("{name}.dra")))
            .current_dir(&dir);
        self.add_bin_to_path(&mut command);
        run_hidden(command, ALLEGRO_TIMEOUT, "allegro")?;

        let report =
            fs::read_to_string(dir.join(format!("{name}.seex_status"))).unwrap_or_default();
        let mut lines = report.lines();
        let status = lines.next().unwrap_or_default().trim();
        let notes: Vec<String> = lines
            .filter_map(|line| line.trim().strip_prefix("NOTE ").map(str::to_string))
            .collect();
        if status != "OK" {
            let detail = if status.is_empty() {
                journal_tail(&dir).unwrap_or_else(|| {
                    "Allegro exited without building the symbol (check license/product)".to_string()
                })
            } else {
                status.to_string()
            };
            return Err(AppError::Other(format!(
                "Allegro footprint {name}: {detail}"
            )));
        }
        for ext in ["dra", "psm"] {
            if !dir.join(format!("{name}.{ext}")).exists() {
                return Err(AppError::Other(format!(
                    "Allegro did not write {name}.{ext}"
                )));
            }
        }
        Ok((dir, notes))
    }

    fn add_bin_to_path(&self, command: &mut Command) {
        let mut paths = vec![self.bin_dir()];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            command.env("PATH", joined);
        }
        command.env("CDSROOT", &self.root);
    }
}

/// Copy the final footprint files from an Allegro work folder: `.dra` / `.psm` into
/// `footprints`; `.pad`, the shape symbols of custom pads (`.ssm`) and their
/// `.dra` drawings into `padstacks` (which may be the same folder).
pub fn collect_footprint_files(
    from: &Path,
    name: &str,
    footprints: &Path,
    padstacks: &Path,
) -> Result<()> {
    if footprints.join(format!("{name}.dra.lck")).exists() {
        return Err(AppError::Other(format!(
            "footprint {name}.dra is open in Allegro; close it and export again"
        )));
    }
    fs::create_dir_all(footprints)?;
    fs::create_dir_all(padstacks)?;
    let shape_symbols: Vec<String> = fs::read_dir(from)?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_ascii_lowercase))
        .filter_map(|file| file.strip_suffix(".ssm").map(str::to_string))
        .collect();
    for entry in fs::read_dir(from)? {
        let path = entry?.path();
        let Some(file) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = file.to_ascii_lowercase();
        if lower == format!("{name}.dra") || lower == format!("{name}.psm") {
            replace_file(&path, &footprints.join(lower))?;
        } else if lower.ends_with(".pad")
            || lower.ends_with(".ssm")
            || lower
                .strip_suffix(".dra")
                .is_some_and(|stem| shape_symbols.iter().any(|s| s == stem))
        {
            replace_file(&path, &padstacks.join(lower))?;
        }
    }
    Ok(())
}

/// What a merge broke: parts of the old library that are gone or changed (other than
/// replaced ones), and new parts that did not arrive.
fn merge_problems(before: Option<&str>, after: &str, new_parts: &[String]) -> Vec<String> {
    let after_parts = package_blocks(after);
    let replaced: std::collections::HashSet<String> = new_parts
        .iter()
        .map(|name| name.to_ascii_uppercase())
        .collect();
    let mut missing = Vec::new();
    let mut changed = Vec::new();
    if let Some(before) = before {
        for (name, block) in package_blocks(before) {
            if replaced.contains(&name) {
                continue;
            }
            match after_parts.get(&name) {
                None => missing.push(name),
                Some(after_block) if *after_block != block => changed.push(name),
                Some(_) => {}
            }
        }
    }
    for name in &replaced {
        if !after_parts.contains_key(name) {
            missing.push(name.clone());
        }
    }
    missing.sort();
    changed.sort();
    let mut problems = Vec::new();
    if !missing.is_empty() {
        problems.push(format!("missing {}", summarize(&missing)));
    }
    if !changed.is_empty() {
        problems.push(format!("changed {}", summarize(&changed)));
    }
    problems
}

fn summarize(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(10).map(String::as_str).collect();
    if names.len() > shown.len() {
        format!("{} (+{} more)", shown.join(", "), names.len() - shown.len())
    } else {
        shown.join(", ")
    }
}

/// Every `<Package>` of a Capture Library XML document, keyed by upper-case name, in a
/// form that ignores indentation and the order of package aliases (Capture reorders
/// them when it rewrites a library).
fn package_blocks(xml: &str) -> std::collections::HashMap<String, String> {
    let mut blocks = std::collections::HashMap::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Package>") {
        let Some(len) = rest[start..].find("</Package>") else {
            break;
        };
        let block = &rest[start..start + len];
        rest = &rest[start + len..];
        let Some(name) = package_names(&format!("{block}</Package>"))
            .into_iter()
            .next()
        else {
            continue;
        };
        let mut aliases = Vec::new();
        let mut body = String::new();
        let mut tail = block;
        while let Some(a) = tail.find("<PackageAlias>") {
            body.push_str(&tail[..a]);
            let end = tail[a..]
                .find("</PackageAlias>")
                .map(|e| a + e + "</PackageAlias>".len())
                .unwrap_or(tail.len());
            aliases.push(
                tail[a..end]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            tail = &tail[end..];
        }
        body.push_str(tail);
        aliases.sort();
        let mut normalized = body.split_whitespace().collect::<Vec<_>>().join(" ");
        for alias in aliases {
            normalized.push(' ');
            normalized.push_str(&alias);
        }
        blocks.insert(name.to_ascii_uppercase(), normalized);
    }
    blocks
}

/// `parts` with its `<DefaultValues>` block replaced by the one of `library`.
fn adopt_library_defaults(parts: &str, library: &str) -> String {
    const OPEN: &str = "<DefaultValues>";
    const CLOSE: &str = "</DefaultValues>";
    let span = |text: &str| -> Option<(usize, usize)> {
        let start = text.find(OPEN)?;
        let end = text[start..].find(CLOSE)? + start + CLOSE.len();
        Some((start, end))
    };
    match (span(parts), span(library)) {
        (Some((ps, pe)), Some((ls, le))) => {
            format!("{}{}{}", &parts[..ps], &library[ls..le], &parts[pe..])
        }
        _ => parts.to_string(),
    }
}

/// A Cadence installation the user bound: the release folder that holds
/// `tools/bin`, and the Allegro product the footprint runs start with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CadenceBinding {
    pub root: PathBuf,
    pub product: Option<String>,
}

/// How deep [`bind`] looks below the picked folder for a release.
const BIND_SEARCH_DEPTH: usize = 3;

/// Finds the Cadence release under `dir` and the Allegro product to use, once, so
/// that an export can go straight to both instead of searching again.
///
/// `dir` may be the release itself (`...\SPB_26.1`), the folder holding the
/// releases (`...\Cadence`, newest release wins) or a folder a few levels above.
pub fn bind(dir: &Path) -> Result<CadenceBinding> {
    let root = release_under(dir, BIND_SEARCH_DEPTH).ok_or_else(|| {
        AppError::Other(format!(
            "No Cadence release found in {} (looked for tools/bin/tclsh.exe, allegro.exe and orDb_Dll_Tcl64.dll)",
            dir.display()
        ))
    })?;
    Ok(CadenceBinding {
        root,
        product: detect_allegro_product(),
    })
}

/// The Allegro product PCB Editor was last started with, or one its license
/// cache lists; `None` when neither names one.
pub fn detect_product() -> Option<String> {
    detect_allegro_product()
}

/// `dir` when it is a release, else the newest `SPB_*` release in it, else the
/// first release found up to `depth` folders further down.
fn release_under(dir: &Path, depth: usize) -> Option<PathBuf> {
    if is_cadence_root(dir) {
        return Some(dir.to_path_buf());
    }
    if let Some(root) = spb_releases_in(dir)
        .into_iter()
        .find(|root| is_cadence_root(root))
    {
        return Some(root);
    }
    if depth == 0 {
        return None;
    }
    let mut folders: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders
        .iter()
        .find_map(|folder| release_under(folder, depth - 1))
}

fn is_cadence_root(root: &Path) -> bool {
    let bin = root.join("tools").join("bin");
    bin.join(exe("tclsh")).is_file()
        && bin.join(exe("allegro")).is_file()
        && bin.join("orDb_Dll_Tcl64.dll").is_file()
}

fn default_install_candidates() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if cfg!(windows) {
        for drive in b'C'..=b'Z' {
            found.extend(spb_releases_in(&PathBuf::from(format!(
                "{}:\\Cadence",
                drive as char
            ))));
        }
    }
    found
}

/// `SPB_*` release folders directly inside `base`, newest first
/// (SPB_25.1 before SPB_23.1 before SPB_17.4).
fn spb_releases_in(base: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut roots: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.to_ascii_uppercase().starts_with("SPB_"))
        })
        .collect();
    roots.sort_by(|a, b| version_key(b).cmp(&version_key(a)));
    roots
}

fn version_key(path: &Path) -> Vec<u32> {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// Allegro product last chosen by the user (`base_license` in pcbenv/allegro.ini), so
/// the batch run does not stop at the product chooser.
/// Layout products that can build footprints, in the order seex tries them when
/// `allegro.ini` names none.
const LAYOUT_PRODUCTS: &[&str] = &[
    "Allegro_X_Designer_Layout",
    "Allegro_X_Designer_Layout_plus",
    "Allegro_X_Professional_Layout",
    "Allegro_X_Platinum_Layout",
    "OrCAD_X_Professional_Layout",
    "OrCAD_X_PCB_Professional_Plus",
    "OrCAD_X_Standard_Layout",
    "Allegro_PCB_Designer",
    "Allegro_PCB_Performance",
    "OrCAD_PCB_Designer_Professional",
    "OrCAD_PCB_Designer_Standard",
];

/// The product PCB Editor was last started with (`pcbenv/allegro.ini`), or else a
/// layout product Allegro's own license cache lists as available.
fn detect_allegro_product() -> Option<String> {
    let homes: Vec<PathBuf> = ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(|var| std::env::var_os(var).map(PathBuf::from))
        .collect();
    for home in &homes {
        let ini = home.join("pcbenv").join("allegro.ini");
        if let Ok(text) = fs::read_to_string(ini)
            && let Some(product) = ini_value(&text, "base_license")
        {
            return Some(product);
        }
    }
    homes
        .iter()
        .find_map(|home| cached_layout_product(&home.join("pcbenv")))
}

/// First of [`LAYOUT_PRODUCTS`] marked available in the newest
/// `license_cache_allegro_*.txt` in `pcbenv`.
fn cached_layout_product(pcbenv: &Path) -> Option<String> {
    let mut caches: Vec<PathBuf> = fs::read_dir(pcbenv)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("license_cache_allegro_") && name.ends_with(".txt")
                })
        })
        .collect();
    caches.sort();
    caches
        .iter()
        .rev()
        .find_map(|cache| layout_product_in_cache(&fs::read_to_string(cache).ok()?))
}

fn layout_product_in_cache(text: &str) -> Option<String> {
    let available: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let feature = fields.next()?;
            fields
                .next()
                .is_some_and(|flag| flag.eq_ignore_ascii_case("YES"))
                .then_some(feature)
        })
        .collect();
    LAYOUT_PRODUCTS
        .iter()
        .find(|product| {
            available
                .iter()
                .any(|feature| feature.eq_ignore_ascii_case(product))
        })
        .map(|product| product.to_string())
}

fn ini_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim().eq_ignore_ascii_case(key) && !value.trim().is_empty())
            .then(|| value.trim().to_string())
    })
}

/// Package names in a Capture Library XML document.
pub fn package_names(xml: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Package>") {
        rest = &rest[start + "<Package>".len()..];
        let Some(defn_end) = rest.find("/>") else {
            break;
        };
        let defn = &rest[..defn_end];
        if let Some(pos) = defn.find(" name=\"") {
            let value = &defn[pos + 7..];
            if let Some(end) = value.find('"') {
                names.push(xml_unescape(&value[..end]));
            }
        }
    }
    names
}

/// (name, pcbFootprint) of each `<Package>` definition in Capture Library XML.
pub fn package_footprints(xml: &str) -> Vec<(String, String)> {
    let attribute = |defn: &str, key: &str| -> Option<String> {
        let pattern = format!(" {key}=\"");
        let start = defn.find(&pattern)? + pattern.len();
        let end = defn[start..].find('"')? + start;
        Some(xml_unescape(&defn[start..end]))
    };
    let mut parts = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Package>") {
        rest = &rest[start + "<Package>".len()..];
        let Some(defn_end) = rest.find("/>") else {
            break;
        };
        let defn = &rest[..defn_end];
        if let Some(name) = attribute(defn, "name") {
            parts.push((name, attribute(defn, "pcbFootprint").unwrap_or_default()));
        }
    }
    parts
}

fn xml_unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn run_hidden(mut command: Command, timeout: Duration, what: &str) -> Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|err| AppError::Other(format!("could not start Cadence {what}: {err}")))?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Other(format!(
                "Cadence {what} did not finish within {}s",
                timeout.as_secs()
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn journal_tail(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("allegro.jrl")).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("ERROR") || line.contains("SeEx"))
        .collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(3)..].join(" | "))
}

fn find_case_insensitive(dir: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.find_map(|entry| {
        let path = entry.ok()?.path();
        path.file_name()
            .and_then(|file| file.to_str())
            .is_some_and(|file| file.eq_ignore_ascii_case(name))
            .then_some(path)
    })
}

/// Copy `from` over `to` through a temporary file so a failed copy never leaves a
/// half-written library behind.
fn replace_file(from: &Path, to: &Path) -> Result<()> {
    let tmp = to.with_extension("seex_tmp");
    fs::copy(from, &tmp)?;
    if to.exists() {
        fs::remove_file(to)?;
    }
    fs::rename(&tmp, to)?;
    Ok(())
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Path as a braced Tcl word with forward slashes.
fn tcl_path(path: &Path) -> String {
    format!("{{{}}}", path.to_string_lossy().replace('\\', "/"))
}

/// Path for a SKILL string literal.
fn skill_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_package_names_from_library_xml() {
        let xml = "<Lib><Package>\n    <Defn alphabeticNumbering=\"1\" name=\"LM358DR2G_C7950\" pcbFootprint=\"x\"/>\n<LibPart/></Package>\
                   <Package><Defn name=\"A&amp;B_C1\"/></Package></Lib>";
        assert_eq!(package_names(xml), vec!["LM358DR2G_C7950", "A&B_C1"]);
        assert_eq!(
            package_footprints(xml),
            vec![
                ("LM358DR2G_C7950".to_string(), "x".to_string()),
                ("A&B_C1".to_string(), String::new())
            ]
        );
    }

    #[test]
    fn reads_allegro_base_license() {
        let ini = "[allegro]\nappmode=generaledit\nbase_license=Allegro_X_Designer_Layout_plus\n";
        assert_eq!(
            ini_value(ini, "base_license").as_deref(),
            Some("Allegro_X_Designer_Layout_plus")
        );
        assert_eq!(ini_value("[x]\nbase_license=\n", "base_license"), None);
    }

    #[test]
    fn picks_a_layout_product_from_the_license_cache() {
        let cache = "# SoftShare license cache file.\nAllegroX_SiP_Pro\t\tYES\n\
                     Allegro_X_Designer_Layout\t\tNO\nOrCAD_X_Professional_Layout\t\tYES\n\
                     Allegro_X_Professional_Layout\t\tYES\n";
        assert_eq!(
            layout_product_in_cache(cache).as_deref(),
            Some("Allegro_X_Professional_Layout")
        );
        assert_eq!(layout_product_in_cache("AllegroX_SiP_Pro\t\tYES\n"), None);

        let dir = std::env::temp_dir().join(format!("seex_lic_cache_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(cached_layout_product(&dir), None);
        fs::write(
            dir.join("license_cache_allegro_24.1-2024.txt"),
            "OrCAD_X_Standard_Layout YES\n",
        )
        .unwrap();
        fs::write(
            dir.join("license_cache_allegro_25.1-2025.txt"),
            "Allegro_X_Designer_Layout YES\n",
        )
        .unwrap();
        assert_eq!(
            cached_layout_product(&dir).as_deref(),
            Some("Allegro_X_Designer_Layout")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prefers_newest_spb_release() {
        let mut roots = vec![
            PathBuf::from("D:/Cadence/SPB_17.4"),
            PathBuf::from("D:/Cadence/SPB_25.1"),
            PathBuf::from("D:/Cadence/SPB_23.1"),
        ];
        roots.sort_by(|a, b| version_key(b).cmp(&version_key(a)));
        assert_eq!(roots[0], PathBuf::from("D:/Cadence/SPB_25.1"));
    }

    #[test]
    fn locate_rejects_folder_without_tools() {
        let dir = std::env::temp_dir().join(format!("seex_no_cadence_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let err = CadenceTools::locate(Some(&dir), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Cadence tools not found"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn locate_accepts_parent_of_spb_release() {
        let dir = std::env::temp_dir().join(format!("seex_cadence_parent_{}", std::process::id()));
        let bin = dir.join("SPB_25.1").join("tools").join("bin");
        fs::create_dir_all(&bin).unwrap();
        for file in [
            exe("tclsh"),
            exe("allegro"),
            "orDb_Dll_Tcl64.dll".to_string(),
        ] {
            fs::write(bin.join(file), b"").unwrap();
        }
        let tools = CadenceTools::locate(Some(&dir), Some("Allegro_PCB")).unwrap();
        assert_eq!(tools.root, dir.join("SPB_25.1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quotes_paths_for_tcl_and_skill() {
        assert_eq!(tcl_path(Path::new("D:\\a b\\x.olb")), "{D:/a b/x.olb}");
        assert_eq!(skill_path(Path::new("D:\\a\\x.il")), "D:/a/x.il");
    }

    #[test]
    fn collects_only_final_footprint_files() {
        let base = std::env::temp_dir().join(format!("seex_fp_collect_{}", std::process::id()));
        let from = base.join("work");
        let to = base.join("out");
        fs::create_dir_all(&from).unwrap();
        for file in [
            "c1_part.dra",
            "c1_part.psm",
            "SX_SO57X195.pad",
            "sx_p1a2b3c4d.ssm",
            "sx_p1a2b3c4d.dra",
            "c1_part.il",
            "run.scr",
            "allegro.jrl",
            "c1_part.log",
            "downrev.log,1",
            "master.tag",
            "c1_part.seex_status",
        ] {
            fs::write(from.join(file), "x").unwrap();
        }
        let listing = |dir: &Path| {
            let mut kept: Vec<String> = fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
                .collect();
            kept.sort();
            kept
        };
        collect_footprint_files(&from, "c1_part", &to, &to).unwrap();
        assert_eq!(
            listing(&to),
            vec![
                "c1_part.dra",
                "c1_part.psm",
                "sx_p1a2b3c4d.dra",
                "sx_p1a2b3c4d.ssm",
                "sx_so57x195.pad"
            ]
        );

        // Separate padstack folder.
        let psm = base.join("psm");
        let pads = base.join("pads");
        collect_footprint_files(&from, "c1_part", &psm, &pads).unwrap();
        assert_eq!(listing(&psm), vec!["c1_part.dra", "c1_part.psm"]);
        assert_eq!(
            listing(&pads),
            vec!["sx_p1a2b3c4d.dra", "sx_p1a2b3c4d.ssm", "sx_so57x195.pad"]
        );

        // A footprint open in Allegro is not overwritten.
        fs::write(psm.join("c1_part.dra.lck"), "x").unwrap();
        let err = collect_footprint_files(&from, "c1_part", &psm, &pads).unwrap_err();
        assert!(err.to_string().contains("open in Allegro"), "{err}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn merge_check_ignores_alias_order_but_not_changes() {
        let part = |name: &str, aliases: &[&str], font: &str| {
            let mut block = format!("<Package>\n  <Defn name=\"{name}\"/>\n");
            for alias in aliases {
                block.push_str(&format!(
                    "  <PackageAlias>\n    <Defn name=\"{alias}\"/>\n  </PackageAlias>\n"
                ));
            }
            block.push_str(&format!(
                "  <LibPart><Font name=\"{font}\"/></LibPart>\n</Package>\n"
            ));
            block
        };
        let before = format!(
            "<Lib>{}{}</Lib>",
            part("SC246", &["A", "B"], "Arial"),
            part("MINE", &[], "Arial")
        );
        let new = vec!["NEW_C1".to_string()];
        // Same parts, aliases reordered and re-indented, plus the new part: fine.
        let after = format!(
            "<Lib>{}{}{}</Lib>",
            part("SC246", &["B", "A"], "Arial").replace("  ", "    "),
            part("MINE", &[], "Arial"),
            part("NEW_C1", &[], "Arial")
        );
        assert!(merge_problems(Some(&before), &after, &new).is_empty());
        // A changed font, a lost part and a missing new part are all reported.
        let after = format!("<Lib>{}</Lib>", part("SC246", &["A", "B"], "Courier New"));
        assert_eq!(
            merge_problems(Some(&before), &after, &new),
            vec![
                "missing MINE, NEW_C1".to_string(),
                "changed SC246".to_string()
            ]
        );
        // A replaced part may change.
        let after = format!(
            "<Lib>{}{}</Lib>",
            part("SC246", &["A", "B"], "Courier New"),
            part("MINE", &[], "Arial")
        );
        assert!(merge_problems(Some(&before), &after, &["SC246".to_string()]).is_empty());
    }

    #[test]
    fn merge_keeps_library_defaults() {
        let parts = "<Lib>\n<Defn name=\"x\"/>\n  <DefaultValues>\n    <Font name=\"Courier New\"/>\n  </DefaultValues>\n<Package/></Lib>";
        let library = "<Lib><DefaultValues><Font name=\"Arial\"/></DefaultValues><Package/></Lib>";
        let merged = adopt_library_defaults(parts, library);
        assert!(merged.contains("Arial") && !merged.contains("Courier"));
        assert!(merged.ends_with("<Package/></Lib>"));
        assert_eq!(adopt_library_defaults(parts, "<Lib/>"), parts);
    }
}

#[cfg(test)]
mod bind_tests {
    use super::{exe, release_under};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn fake_release(root: &Path) {
        let bin = root.join("tools").join("bin");
        fs::create_dir_all(&bin).unwrap();
        for name in [
            exe("tclsh"),
            exe("allegro"),
            "orDb_Dll_Tcl64.dll".to_string(),
        ] {
            fs::write(bin.join(name), b"").unwrap();
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seex_bind_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn binds_the_release_itself_the_newest_one_or_one_further_down() {
        let dir = scratch("releases");
        let cadence = dir.join("EDA").join("Cadence");
        fake_release(&cadence.join("SPB_17.4"));
        fake_release(&cadence.join("SPB_26.1"));
        // Not a release: no tools in it.
        fs::create_dir_all(cadence.join("SPB_99.0")).unwrap();

        let newest = cadence.join("SPB_26.1");
        assert_eq!(release_under(&newest, 3), Some(newest.clone()));
        assert_eq!(release_under(&cadence, 3), Some(newest.clone()));
        assert_eq!(release_under(&dir, 3), Some(newest));
        assert_eq!(release_under(&dir, 0), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_without_cadence_binds_nothing() {
        let dir = scratch("empty");
        fs::create_dir_all(dir.join("a").join("b")).unwrap();
        assert_eq!(release_under(&dir, 3), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
