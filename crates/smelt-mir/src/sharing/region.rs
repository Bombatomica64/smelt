//! What is used of the value a name holds: `Region` in `Settled` of the proofs.

use std::collections::BTreeSet;

use super::{Name, Path, Step};

/// What a name holds at `path` and further in, but for what is at the paths
/// `but` and further in.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Region {
    /// The name.
    pub name: Name,
    /// The path from its value.
    pub path: Path,
    /// The paths left out.
    pub but: BTreeSet<Path>,
}

impl Region {
    /// What `name` holds at `path` and further in.
    pub(super) const fn at(name: Name, path: Path) -> Self {
        Self {
            name,
            path,
            but: BTreeSet::new(),
        }
    }

    /// Everything that `name` holds.
    pub(super) const fn whole(name: Name) -> Self {
        Self::at(name, Path::new())
    }

    /// Whether something at `path`, or further in, belongs to it.
    pub(super) fn hits(&self, path: &Path) -> bool {
        let deepest = if self.path.starts_with(path) {
            &self.path
        } else if path.starts_with(&self.path) {
            path
        } else {
            return false;
        };
        !self.but.iter().any(|out| deepest.starts_with(out))
    }

    /// Whether all of `other` belongs to it.
    fn has(&self, other: &Self) -> bool {
        self.name == other.name
            && other.path.starts_with(&self.path)
            && !self.but.iter().any(|out| other.hits(out))
    }

    /// What is left of it without what is at `path`, if anything.
    fn without(mut self, path: &Path) -> Option<Self> {
        if self.path.starts_with(path) {
            return None;
        }
        if self.hits(path) {
            self.but.retain(|out| !out.starts_with(path));
            self.but.insert(path.clone());
        }
        Some(self)
    }
}

/// What is used later, of every name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Later(BTreeSet<Region>);

impl Later {
    /// The regions.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Region> {
        self.0.iter()
    }

    /// Whether all of `region` is used later.
    fn has(&self, region: &Region) -> bool {
        self.0.iter().any(|known| known.has(region))
    }

    /// Whether everything in `other` is used later.
    pub(super) fn includes(&self, other: &Self) -> bool {
        other.0.iter().all(|region| self.has(region))
    }

    /// Adds `region`.
    fn add(&mut self, region: Region) {
        if !self.has(&region) {
            self.0.retain(|known| !region.has(known));
            self.0.insert(region);
        }
    }

    /// Adds everything in `other`.
    pub(super) fn extend(&mut self, other: &Self) {
        for region in &other.0 {
            self.add(region.clone());
        }
    }

    /// What is used from `step` on, where this is used after it.
    pub(super) fn before(&mut self, step: &Step) {
        if let Some((name, path)) = step.replaces() {
            let known = std::mem::take(&mut self.0).into_iter();
            self.0 = known
                .filter_map(|region| {
                    if region.name == name {
                        region.without(path)
                    } else {
                        Some(region)
                    }
                })
                .collect();
        }
        for region in step.uses() {
            self.add(region);
        }
    }
}
