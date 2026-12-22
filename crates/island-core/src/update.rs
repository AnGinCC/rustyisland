//! rustyfiles installs each version of an add-on in its own folder beside the others and deletes the old one, which
//! leaves "start with Windows" pointing at nothing until the new one has run. The running island watches for that.

use std::path::{Path, PathBuf};

/// The program of another installed version, when `exe` lives in `<id>/<version>/` and `<id>/installed.json` names
/// a different one.
pub fn other_version(exe: &Path, installed_json: &str) -> Option<PathBuf> {
    #[derive(serde::Deserialize)]
    struct Installed {
        version: String,
        exe: String,
    }
    let i: Installed = serde_json::from_str(installed_json).ok()?;
    let version_dir = exe.parent()?;
    let plain = |s: &str| !s.is_empty() && !s.contains(['/', '\\', ':']) && s != "..";
    if !plain(&i.version) || !plain(&i.exe) || version_dir.file_name()?.to_str()? == i.version {
        return None;
    }
    Some(version_dir.parent()?.join(i.version).join(i.exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_different_version_is_reported() {
        let exe = Path::new("a/rustyisland/0.5.6/rustyisland.exe");
        let json = |v: &str| format!(r#"{{"version":"{v}","exe":"rustyisland.exe"}}"#);
        assert_eq!(other_version(exe, &json("0.5.6")), None);
        assert_eq!(other_version(exe, &json("0.5.7")), Some(PathBuf::from("a/rustyisland/0.5.7/rustyisland.exe")));
        assert_eq!(other_version(exe, &json("..")), None);
    }
}
