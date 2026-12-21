//! Portable mode: when rustyfiles runs as a portable copy (or with its own `RUSTYFILES_CONFIG_DIR`), its add-ons live in
//! `<data>\addons\<name>\<version>\<name>.exe`, and the island keeps its files there too, so the whole folder moves as one.

use std::path::{Path, PathBuf};

/// Where the island keeps its files, and where rustyfiles keeps its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Portable {
    /// The island's folder: `<data>\addons\rustyisland\data` (it survives a version change, which gets a folder of its own).
    pub own: PathBuf,
    /// rustyfiles' data folder (its settings, its cached calendar feeds).
    pub rustyfiles: PathBuf,
}

/// `exe` is the island's program. `config_dir` is `RUSTYFILES_CONFIG_DIR` when it is set; `is_file` says whether a path is a file.
/// `None` for an ordinary install: the add-ons are then in `%LOCALAPPDATA%\rustyfiles-addons`, not in a folder called `addons`
/// that belongs to a data folder.
pub fn detect(exe: &Path, config_dir: Option<&Path>, is_file: &dyn Fn(&Path) -> bool) -> Option<Portable> {
    let version_dir = exe.parent()?;
    let addon_dir = version_dir.parent()?;
    let addons = addon_dir.parent()?;
    if !addons.file_name()?.to_string_lossy().eq_ignore_ascii_case("addons") {
        return None;
    }
    let data = addons.parent()?;
    let configured = config_dir.is_some_and(|c| same(c, data));
    let portable = data.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("data"))
        && data.parent().is_some_and(|root| is_file(&root.join(".portable")));
    (configured || portable).then(|| Portable { own: addon_dir.join("data"), rustyfiles: data.to_path_buf() })
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portable_copy_keeps_the_island_in_its_own_folder() {
        let exe = Path::new("D:/rf/data/addons/rustyisland/0.5.0/rustyisland.exe");
        let p = detect(exe, None, &|f| f == Path::new("D:/rf/.portable")).unwrap();
        assert_eq!(p.own, Path::new("D:/rf/data/addons/rustyisland/data"));
        assert_eq!(p.rustyfiles, Path::new("D:/rf/data"));
    }

    #[test]
    fn a_copy_with_its_own_config_dir_does_too() {
        let exe = Path::new("E:/cfg/addons/rustyisland/0.5.0/rustyisland.exe");
        assert!(detect(exe, Some(Path::new("E:/cfg")), &|_| false).is_some());
        assert!(detect(exe, Some(Path::new("E:/other")), &|_| false).is_none());
    }

    #[test]
    fn an_ordinary_install_is_not_portable() {
        let exe = Path::new("C:/Users/x/AppData/Local/rustyfiles-addons/rustyisland/0.5.0/rustyisland.exe");
        assert!(detect(exe, None, &|_| true).is_none());
        let old = Path::new("C:/Users/x/AppData/Local/rustyfiles/addons/rustyisland/0.2.0/rustyisland.exe");
        assert!(detect(old, None, &|_| false).is_none());
    }
}
