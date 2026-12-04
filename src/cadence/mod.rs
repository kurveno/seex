//! Cadence back end: builds final OrCAD Capture (`.olb`) and Allegro (`.dra`, `.psm`,
//! `.pad`) library files from the same EasyEDA conversion the KiCad exporter uses,
//! by running the locally installed Cadence tools headlessly.

pub mod allegro;
pub mod capture;
pub mod classify;
pub mod ipc7351;
pub mod ipc7352;
pub mod library_models;
// The read-back of exported symbols and footprints, kept for the tests.
#[cfg(test)]
pub mod preview;
pub mod shape_pad;
pub mod step_mesh;
pub mod step_place;
pub mod symbol_layout;
pub mod text_rules;
pub mod tools;
pub mod workflow;

#[cfg(test)]
mod tests;

pub use workflow::{
    CadenceBatchOptions, CadenceBatchSummary, CadenceExportOptions, CadenceLayout, CadencePaths,
    export_cadence_batch,
};

/// The one schematic library every part goes into, under `<library folder>/symbols`.
pub const LIBRARY_OLB: &str = "Cadence_User_Libs.olb";

/// (.olb, footprints, padstacks, 3D) inside the library folder `root`:
/// `symbols/Cadence_User_Libs.olb`, `footprints`, `padstacks` and `3D` (one flat
/// folder: models are told apart by file name).
pub fn library_layout(root: &str) -> (String, String, String, String) {
    let (root, sep) = if cfg!(windows) {
        (root.replace('/', "\\"), "\\")
    } else {
        (root.to_string(), "/")
    };
    let root = root.trim_end_matches(['/', '\\']).to_string();
    (
        format!("{root}{sep}symbols{sep}{LIBRARY_OLB}"),
        format!("{root}{sep}footprints"),
        format!("{root}{sep}padstacks"),
        format!("{root}{sep}3D"),
    )
}

/// A picked folder as a symbol library: `<folder>/Cadence_User_Libs.olb`.
pub fn olb_in_folder(folder: &str) -> String {
    let folder = folder.trim().trim_end_matches(['/', '\\']);
    let sep = if folder.contains('/') && !folder.contains('\\') {
        "/"
    } else {
        "\\"
    };
    format!("{folder}{sep}{LIBRARY_OLB}")
}

#[cfg(test)]
mod layout_tests {
    use super::{library_layout, olb_in_folder};

    #[test]
    fn picked_folders_become_library_paths() {
        assert_eq!(
            olb_in_folder(r"D:\Libs\symbols\"),
            r"D:\Libs\symbols\Cadence_User_Libs.olb"
        );
        assert_eq!(
            olb_in_folder("/libs/sym"),
            "/libs/sym/Cadence_User_Libs.olb"
        );
    }

    #[test]
    fn library_folder_gives_the_rules_layout() {
        let (olb, fp, pad, models) = library_layout("E:/Cadence/Cadence_User_Libs");
        let sep = if cfg!(windows) { "\\" } else { "/" };
        let root = if cfg!(windows) {
            "E:\\Cadence\\Cadence_User_Libs"
        } else {
            "E:/Cadence/Cadence_User_Libs"
        };
        assert_eq!(olb, format!("{root}{sep}symbols{sep}Cadence_User_Libs.olb"));
        assert_eq!(fp, format!("{root}{sep}footprints"));
        assert_eq!(pad, format!("{root}{sep}padstacks"));
        assert_eq!(models, format!("{root}{sep}3D"));
    }
}
