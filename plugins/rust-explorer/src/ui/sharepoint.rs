//! OneDrive registers each synced SharePoint library separately from its own user folder.
use super::{NavItem, Section, nav_sections::head, pins, section_folded};
use std::path::{Component, Path, PathBuf, Prefix};
use winrust_common::reg;

const PROVIDERS: &str = r"HKCU\Software\SyncEngines\Providers\OneDrive";

fn local_library(kind: &str, mount: &str) -> Option<PathBuf> {
    // personal and mysite also use SharePoint URLs; only teamsite is a shared library.
    if !kind.eq_ignore_ascii_case("teamsite") { return None; }
    let path = Path::new(mount);
    let Some(Component::Prefix(prefix)) = path.components().next() else { return None; };
    if !matches!(prefix.kind(), Prefix::Disk(_)) || !path.is_absolute() || path.file_name().is_none()
        || path.components().any(|c| c == Component::ParentDir) { return None; }
    Some(path.components().collect())
}

fn section(paths: impl Iterator<Item = PathBuf>, folded: bool) -> Vec<NavItem> {
    let mut rows: Vec<NavItem> = Vec::new();
    for path in paths {
        let Some(name) = path.file_name() else { continue; };
        if folded { return vec![head(Section::SharePoint, "SharePoint")]; }
        if rows.iter().any(|it| pins::same_path(&it.path, &path)) { continue; }
        rows.push(NavItem { title: name.to_string_lossy().into_owned(), path, glyph: "\u{E8B7}", cap: None, sec: None });
    }
    if rows.is_empty() { return rows; }
    rows.sort_by_cached_key(|it| it.title.to_lowercase());
    rows.insert(0, head(Section::SharePoint, "SharePoint"));
    rows
}

pub(super) fn rows() -> Vec<NavItem> {
    let paths = reg::subkeys(PROVIDERS).into_iter().filter_map(|id| {
        let key = format!(r"{PROVIDERS}\{id}");
        let path = local_library(&reg::get_text(&key, "LibraryType")?, &reg::get_text(&key, "MountPoint")?)?;
        path.is_dir().then_some(path)
    });
    section(paths, section_folded(Section::SharePoint))
}

pub(super) fn refresh() {
    // The section, if present, ends just before Drives. Avoid rescanning drives on every activation.
    let new = rows();
    let changed = super::nav_pins::NAV.with_borrow(|nav| {
        let Some(end) = nav.iter().position(|it| it.sec == Some(Section::Drives)) else { return false; };
        let start = nav[..end].iter().position(|it| it.sec == Some(Section::SharePoint)).unwrap_or(end);
        nav[start..end] != new
    });
    if changed { super::nav_refresh(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_team_libraries() {
        for kind in ["personal", "mysite", ""] {
            assert!(local_library(kind, r"C:\OneDrive").is_none());
        }
        for path in ["", "relative", r"D:folder", r"D:\", r"D:\org\..\other", r"\\server\share\folder", "https://example.org/site"] {
            assert!(local_library("teamsite", path).is_none(), "{path}");
        }
        assert_eq!(local_library("TeamSite", r"D:\Org\งาน\"), Some(PathBuf::from(r"D:\Org\งาน")));
    }

    #[test]
    fn libraries_are_sorted_and_deduplicated_by_mount() {
        let paths = [r"C:\Org\Z", r"D:\Org\alpha", r"c:\org\z\", r"D:\Org\Z"];
        let mounts = || paths.iter().filter_map(|p| local_library("teamsite", p));
        let rows = section(mounts(), false);
        assert_eq!(rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["SharePoint", "alpha", "Z", "Z"]);
        assert_eq!(rows[1].path, Path::new(paths[1]));
        assert_eq!(rows[2].path, Path::new(paths[0]));
        assert_eq!(rows[3].path, Path::new(paths[3]));
        assert!(rows[0].sec == Some(Section::SharePoint) && rows[0].path.as_os_str().is_empty());
        assert!(section(mounts(), true) == rows[..1]);
        assert!(section(std::iter::empty(), false).is_empty());
    }
}
