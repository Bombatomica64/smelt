//! Where each closure is constructed, derived from the bodies.
//!
//! A [`crate::MirClosure`] is built by exactly one [`Rvalue::Closure`], and
//! that construction's `captures` operands are the authoritative record of what
//! it captures from which local of which body. The closure table also keeps a
//! `source_local` per capture because the backend reads it everywhere, so the
//! two copies must agree after any pass that rewrites operands.
//!
//! The site is therefore the source and `source_local` the derived copy:
//! [`sync_capture_sources`] rewrites every `source_local` from its site, and
//! [`crate::opt::optimize`] runs it after every pass. The validator checks
//! that they agree, so a pass that leaves them apart fails validation.

use std::collections::HashMap;

use crate::{BodyOwner, ClosureId, FuncId, Mir, Operand, Rvalue, Statement};

/// One closure construction: the body it is in and the operands it captures.
#[derive(Debug, Clone, Copy)]
pub struct ClosureSite<'a> {
    /// The body holding the `Rvalue::Closure`.
    pub owner: BodyOwner,
    /// Its captured operands, in capture order.
    pub captures: &'a [Operand],
}

/// What a scan found for one closure id.
#[derive(Debug, Clone, Copy)]
pub enum SiteLookup<'a> {
    /// No body constructs the closure (its construction was removed as dead).
    Unconstructed,
    /// Exactly one body constructs it, once.
    One(ClosureSite<'a>),
    /// More than one construction: the table entry is shared, which no
    /// lowering produces and the validator rejects.
    Many,
}

impl Mir {
    /// The construction site of every closure, indexed by [`ClosureId`].
    #[must_use]
    pub fn closure_sites(&self) -> Vec<SiteLookup<'_>> {
        let mut sites = vec![SiteLookup::Unconstructed; self.closures.len()];
        for body in self.bodies() {
            for block in body.blocks {
                for statement in &block.statements {
                    let value = match statement {
                        Statement::Assign { value, .. }
                        | Statement::AssignPlace { value, .. }
                        | Statement::DictEntryUpdate { value, .. } => value,
                        Statement::StorageLive(_) => continue,
                    };
                    let Rvalue::Closure { id, captures } = value else {
                        continue;
                    };
                    let Some(slot) = sites.get_mut(id.index()) else {
                        continue;
                    };
                    *slot = match slot {
                        SiteLookup::Unconstructed => SiteLookup::One(ClosureSite {
                            owner: body.owner,
                            captures,
                        }),
                        SiteLookup::One(_) | SiteLookup::Many => SiteLookup::Many,
                    };
                }
            }
        }
        sites
    }

    /// The function each closure is written in, at any depth.
    #[must_use]
    pub fn closure_owners(&self) -> HashMap<ClosureId, FuncId> {
        let sites: HashMap<ClosureId, BodyOwner> = self
            .closures
            .iter()
            .zip(self.closure_sites())
            .filter_map(|(closure, site)| match site {
                SiteLookup::One(found) => Some((closure.id, found.owner)),
                SiteLookup::Unconstructed | SiteLookup::Many => None,
            })
            .collect();
        let owner = |id: ClosureId| {
            let mut body = BodyOwner::Closure(id);
            for _ in 0..=sites.len() {
                match body {
                    BodyOwner::Function(function) => return Some(function),
                    BodyOwner::Closure(inner) => body = *sites.get(&inner)?,
                }
            }
            None
        };
        sites
            .keys()
            .filter_map(|id| Some((*id, owner(*id)?)))
            .collect()
    }
}

/// A closure and the local each of its captures' site operands reads.
type DerivedSources = (ClosureId, Vec<Option<crate::LocalId>>);

/// Rewrite each capture's `source_local` to the local its construction site
/// reads, so the table entry agrees with the site.
///
/// A capture whose site operand is not a plain local (or whose closure has no
/// single site) is left alone; the validator reports it.
pub fn sync_capture_sources(mir: &mut Mir) {
    let derived: Vec<DerivedSources> = mir
        .closure_sites()
        .into_iter()
        .zip(&mir.closures)
        .filter_map(|(lookup, closure)| match lookup {
            SiteLookup::One(site) => Some((
                closure.id,
                site.captures.iter().map(Operand::local).collect(),
            )),
            SiteLookup::Unconstructed | SiteLookup::Many => None,
        })
        .collect();
    for (id, locals) in derived {
        let Some(closure) = mir.closures.get_mut(id.index()) else {
            continue;
        };
        for (capture, derived_local) in closure.captures.iter_mut().zip(locals) {
            if let Some(local) = derived_local {
                capture.source_local = local;
            }
        }
    }
}

/// Remove the closures no body constructs, and those only they construct, from
/// the table. The backend reads every entry, so one left behind asks for the
/// helpers and types its body uses.
pub fn remove_unconstructed_closures(mir: &mut Mir) {
    let sites = mir.closure_sites();
    let mut kept = vec![false; sites.len()];
    // A closure is built if a function builds it, or a closure that is built.
    loop {
        let before = kept.iter().filter(|built| **built).count();
        for (index, lookup) in sites.iter().enumerate() {
            let built = match lookup {
                SiteLookup::Unconstructed => false,
                SiteLookup::One(site) => match site.owner {
                    BodyOwner::Function(_) => true,
                    BodyOwner::Closure(owner) => kept.get(owner.index()) == Some(&true),
                },
                SiteLookup::Many => true,
            };
            if let Some(slot) = kept.get_mut(index) {
                *slot = built;
            }
        }
        if kept.iter().filter(|built| **built).count() == before {
            break;
        }
    }
    if kept.iter().all(|built| *built) {
        return;
    }
    let mut renumbered: HashMap<ClosureId, ClosureId> = HashMap::new();
    let mut flags = kept.into_iter();
    mir.closures.retain_mut(|closure| {
        let built = flags.next().unwrap_or(true);
        if built {
            let next = ClosureId(u32::try_from(renumbered.len()).unwrap_or(u32::MAX));
            renumbered.insert(closure.id, next);
            closure.id = next;
        }
        built
    });
    let functions = mir
        .functions
        .iter_mut()
        .map(|function| &mut function.blocks);
    let closures = mir.closures.iter_mut().map(|closure| &mut closure.blocks);
    for value in functions
        .chain(closures)
        .flatten()
        .flat_map(|block| &mut block.statements)
        .filter_map(Statement::value_mut)
    {
        if let Rvalue::Closure { id, .. } = value
            && let Some(next) = renumbered.get(id)
        {
            *id = *next;
        }
    }
}
