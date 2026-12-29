//! What is used of the value a name holds: `Region` in `Settled` of the proofs.

use std::collections::{BTreeMap, BTreeSet};

use super::{Name, Path, Step};

/// What a name holds at `path` and further in, but for what is at the paths
/// `but` and further in.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Region {
    /// The path from its value.
    path: Path,
    /// The paths left out.
    but: BTreeSet<Path>,
    /// Whether it is only that something is still there at `path` itself: a store
    /// into a part asks it of all that is around the part, and nothing of what
    /// lies beside it.
    is_single: bool,
}

impl Region {
    /// What is at `path` and further in.
    pub(super) const fn at(path: Path) -> Self {
        Self {
            path,
            but: BTreeSet::new(),
            is_single: false,
        }
    }

    /// Everything the name holds.
    pub(super) const fn whole() -> Self {
        Self::at(Path::new())
    }

    /// What is around the part at `path`, from the outside in.
    pub(super) fn around(path: &Path) -> impl Iterator<Item = Self> {
        (0..path.len()).map(|length| Self {
            path: path.iter().take(length).copied().collect(),
            but: BTreeSet::new(),
            is_single: true,
        })
    }

    /// Whether something at `path`, or further in, belongs to it.
    pub(super) fn hits(&self, path: &Path) -> bool {
        let deepest = if self.path.starts_with(path) {
            &self.path
        } else if path.starts_with(&self.path) && !self.is_single {
            path
        } else {
            return false;
        };
        !self.but.iter().any(|out| deepest.starts_with(out))
    }

    /// Whether all of `other` belongs to it.
    fn has(&self, other: &Self) -> bool {
        if self.is_single {
            return other.is_single && self.path == other.path;
        }
        other.path.starts_with(&self.path) && !self.but.iter().any(|out| other.hits(out))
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

/// What is used later, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Later(BTreeMap<Name, Vec<Region>>);

impl Later {
    /// The regions, each with its name.
    pub(super) fn iter(&self) -> impl Iterator<Item = (Name, &Region)> {
        let names = self.0.iter();
        names.flat_map(|(name, regions)| regions.iter().map(|region| (*name, region)))
    }

    /// The names of which something is used.
    pub(super) fn names(&self) -> impl Iterator<Item = Name> {
        self.0.keys().copied()
    }

    /// Whether some of what `name` holds at `path` is used later.
    pub(super) fn needs(&self, name: Name, path: &Path) -> bool {
        let mut regions = self.0.get(&name).into_iter().flatten();
        regions.any(|region| region.hits(path))
    }

    /// Whether everything in `other` is used later.
    pub(super) fn includes(&self, other: &Self) -> bool {
        other.iter().all(|(name, region)| {
            let known = self.0.get(&name);
            known.is_some_and(|regions| regions.iter().any(|one| one.has(region)))
        })
    }

    /// Adds `region` of `name`. Whether it is new.
    fn add(&mut self, name: Name, region: Region) -> bool {
        let known = self.0.entry(name).or_default();
        let is_new = !known.iter().any(|one| one.has(&region));
        if is_new {
            known.retain(|one| !region.has(one));
            known.push(region);
        }
        is_new
    }

    /// Adds everything in `other`. Whether some of it is new.
    pub(super) fn extend(&mut self, other: &Self) -> bool {
        let mut is_new = false;
        for (name, region) in other.iter() {
            is_new |= self.add(name, region.clone());
        }
        is_new
    }

    /// Makes what is used after `step` what is used from it on.
    pub(super) fn step_back(&mut self, step: &Step) {
        if let Some((name, path)) = step.replaces()
            && let Some(regions) = self.0.remove(&name)
        {
            let each = regions.into_iter();
            let left: Vec<_> = each.filter_map(|one| one.without(path)).collect();
            if !left.is_empty() {
                self.0.insert(name, left);
            }
        }
        step.for_each_use(|name, region| {
            self.add(name, region);
        });
    }
}
