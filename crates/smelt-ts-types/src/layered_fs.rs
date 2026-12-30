//! The checker's file system: the in-memory program over the installed packages.
//!
//! The program's own files (Smelt's sources, generated declarations, the
//! vendored `@types/node`) are in memory, keyed under [`ROOT`]. A module the
//! program imports from an installed package (`node_modules/x`, with its
//! `package.json` `types` and `.d.ts` files) is not one of them, and `tsc`
//! would read it from disk. So a lookup the memory layer cannot answer falls
//! through to the real file system, but only for a path inside a
//! `node_modules` directory: the program's sources come from memory alone,
//! which is how a typed version laid over an installed file (in memory, at the
//! installed path) takes the place of what is on disk.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the file system is built by the program builder in a sibling module"
)]

use std::sync::Arc;
use std::time::SystemTime;

use tsrs_vfs::{Entries, FS, FileInfo};

/// Virtual directory holding the analysed sources and the generated
/// `tsconfig.json`: the in-memory layer's namespace, which every path under it
/// is read from memory and every disk path is re-rooted beneath.
pub(crate) const ROOT: &str = "/smelt";

/// The in-memory program, with shared static declarations and installed
/// packages read from disk.
pub(crate) struct LayeredFs {
    /// Immutable vendored declarations (`@types/node`, test frameworks),
    /// shared across every program in the process.
    static_base: Arc<dyn FS>,
    /// The program's own files and generated `tsconfig.json`.
    memory: Arc<dyn FS>,
    /// The real file system.
    disk: &'static dyn FS,
}

impl LayeredFs {
    /// `static_base` and `memory` over the real file system.
    ///
    /// `static_base` takes precedence over `memory` on colliding paths, matching
    /// the precedence of appending vendored declarations after user inputs in a
    /// single map.
    pub(crate) fn new(static_base: Arc<dyn FS>, memory: Arc<dyn FS>) -> Self {
        Self {
            static_base,
            memory,
            disk: tsrs_vfs::osvfs::fs(),
        }
    }

    /// Merges `added` directory entries into `entries` without duplicating
    /// names.
    fn merge_entries(entries: &mut Entries, added: Entries) {
        for file in added.files {
            if !entries.files.contains(&file) {
                entries.files.push(file);
            }
        }
        for directory in added.directories {
            if !entries.directories.contains(&directory) {
                entries.directories.push(directory);
            }
        }
        entries.symlinks = match (entries.symlinks.take(), added.symlinks) {
            (Some(mut existing), Some(extra)) => {
                existing.extend(extra);
                Some(existing)
            }
            (Some(only), None) | (None, Some(only)) => Some(only),
            (None, None) => None,
        };
    }

    /// The disk path of a program path inside an installed package's tree
    /// (`/smelt/home/me/app/node_modules/geom/index.d.ts` →
    /// `/home/me/app/node_modules/geom/index.d.ts`), or `None`. The vendored
    /// declarations at `/smelt/node_modules` are the program's, not the disk's.
    fn disk_path(path: &str) -> Option<String> {
        let rest = path.strip_prefix(ROOT)?.strip_prefix('/')?;
        if rest.starts_with("node_modules/") || rest == "node_modules" {
            return None;
        }
        rest.split('/')
            .any(|segment| segment == "node_modules")
            .then(|| format!("/{rest}"))
    }
}

impl FS for LayeredFs {
    fn use_case_sensitive_file_names(&self) -> bool {
        self.memory.use_case_sensitive_file_names()
    }

    fn file_exists(&self, path: &str) -> bool {
        self.static_base.file_exists(path)
            || self.memory.file_exists(path)
            || Self::disk_path(path).is_some_and(|disk| self.disk.file_exists(&disk))
    }

    fn read_file(&self, path: &str) -> Option<String> {
        self.static_base
            .read_file(path)
            .or_else(|| self.memory.read_file(path))
            .or_else(|| Self::disk_path(path).and_then(|disk| self.disk.read_file(&disk)))
    }

    fn write_file(&self, path: &str, data: &str) -> Result<(), String> {
        self.memory.write_file(path, data)
    }

    fn append_file(&self, path: &str, data: &str) -> Result<(), String> {
        self.memory.append_file(path, data)
    }

    fn remove(&self, path: &str) -> Result<(), String> {
        self.memory.remove(path)
    }

    fn chtimes(&self, path: &str, a_time: SystemTime, m_time: SystemTime) -> Result<(), String> {
        self.memory.chtimes(path, a_time, m_time)
    }

    fn directory_exists(&self, path: &str) -> bool {
        self.static_base.directory_exists(path)
            || self.memory.directory_exists(path)
            || Self::disk_path(path).is_some_and(|disk| self.disk.directory_exists(&disk))
    }

    fn get_accessible_entries(&self, path: &str) -> Entries {
        let mut entries = self.memory.get_accessible_entries(path);
        Self::merge_entries(&mut entries, self.static_base.get_accessible_entries(path));
        if let Some(disk) = Self::disk_path(path) {
            Self::merge_entries(&mut entries, self.disk.get_accessible_entries(&disk));
        }
        entries
    }

    fn stat(&self, path: &str) -> Option<FileInfo> {
        self.static_base
            .stat(path)
            .or_else(|| self.memory.stat(path))
            .or_else(|| Self::disk_path(path).and_then(|disk| self.disk.stat(&disk)))
    }

    fn realpath(&self, path: &str) -> String {
        if self.static_base.file_exists(path) || self.static_base.directory_exists(path) {
            return self.static_base.realpath(path);
        }
        if self.memory.file_exists(path) || self.memory.directory_exists(path) {
            return self.memory.realpath(path);
        }
        match Self::disk_path(path) {
            Some(disk) if self.disk.file_exists(&disk) || self.disk.directory_exists(&disk) => {
                format!("{ROOT}{}", self.disk.realpath(&disk))
            }
            _ => self.memory.realpath(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LayeredFs;

    /// Only an installed package's tree is read from disk.
    #[test]
    fn only_installed_packages_fall_through() {
        assert_eq!(
            LayeredFs::disk_path("/smelt/home/me/app/node_modules/geom/index.d.ts").as_deref(),
            Some("/home/me/app/node_modules/geom/index.d.ts")
        );
        assert_eq!(LayeredFs::disk_path("/smelt/home/me/app/src/main.ts"), None);
        assert_eq!(
            LayeredFs::disk_path("/smelt/node_modules/@types/node/index.d.ts"),
            None
        );
        assert_eq!(LayeredFs::disk_path("/elsewhere/node_modules/x"), None);
    }
}
