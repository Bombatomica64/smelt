//! Which spreads of an object literal have to read their object where they stand.
//!
//! ```ts
//! const b: Item = { ...a, n: change() };
//! ```
//!
//! JavaScript copies the properties of `a` before it calls `change`. The lowering
//! binds `a`, evaluates the later properties, and then builds the object from what
//! the bound one holds. That is the same unless what runs in between may store into
//! the object ([`RecordStores`]), or reading a property has an effect of its own: a
//! getter runs in its turn, and also for a property that a later one replaces. An
//! object that the body copied for this spread alone ([`Uses::is_own_copy`]) has neither.
//!
//! `proofs/src/Spread.antt` proves that where no store counts, reading late reads the
//! same.

use std::collections::{HashMap, HashSet};

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{RecordMerge, Symbol, Type, TypeId, TypeInterner};

use super::record_stores::{Objects, RecordStores, objects};
use super::{Analysis, Frame, Runs, Site, for_each_site, site_value};
use crate::flow_graph::FlowGraph;
use crate::getters::Getters;
use crate::json_extras::extras_records;
use crate::{BasicBlock, BodyOwner, LocalId, Mir, MirBody, Read, Rvalue, Statement, Terminator};

/// How the literal around a spread takes the properties of its object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) enum Taking {
    /// Those it wants, each by a read of its field ([`Rvalue::RecordSpread`]).
    Fields,
    /// The same, of an object with more to it than those fields: a getter,
    /// properties its type does not declare, or keys it may lack.
    Object,
    /// All it has, whatever they are ([`Rvalue::DictAssign`]).
    Merge,
}

/// A spread, by what its object is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) struct SpreadRead {
    /// The body the literal is in.
    pub(crate) body: BodyOwner,
    /// The block and the statement that bind the object, where the spread stands.
    pub(crate) bound: Site,
    /// The local bound there, which only this spread reads.
    pub(crate) source: LocalId,
    /// The type of the object.
    pub(crate) ty: TypeId,
    /// How its properties are taken.
    pub(crate) taking: Taking,
    /// Whether they have to be taken there, not when the literal is built.
    pub(crate) is_first: bool,
}

/// A spread, and what may run between it and the building of its literal.
struct Spread {
    /// The spread.
    read: SpreadRead,
    /// Whether the literal has a property after it.
    is_followed: bool,
    /// Whether its object is a copy that nothing else holds ([`Uses::is_own_copy`]).
    is_own: bool,
    /// The sites in between.
    between: Vec<Site>,
    /// Those that may store into an object or run program code.
    acting: Vec<Site>,
}

/// The spreads of the literals of `mir`.
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) fn spread_reads(mir: &Mir) -> Vec<SpreadRead> {
    let mut spreads: Vec<Spread> = mir
        .bodies()
        .flat_map(|body| spreads_of(mir, body))
        .collect();
    if spreads.is_empty() {
        return Vec::new();
    }
    let getters = Getters::of_mir(mir);
    let mut in_question = false;
    for spread in &mut spreads {
        let has_getter = !spread.is_own && getters.spread_may_run(mir, spread.read.ty);
        if has_getter && spread.read.taking == Taking::Fields {
            spread.read.taking = Taking::Object;
        }
        spread.read.is_first = has_getter
            && (!spread.acting.is_empty()
                || (spread.read.taking == Taking::Object && spread.is_followed));
        in_question |= !spread.read.is_first && !spread.acting.is_empty();
    }
    if in_question {
        let mut analysis = Analysis::new(mir);
        analysis.solve_effects();
        let stores = Stores {
            all: analysis.every_store(),
            objects: objects(mir),
            analysis,
        };
        for spread in &mut spreads {
            spread.read.is_first |= stores.may_reach(spread);
        }
    }
    let extras: HashSet<Symbol> = extras_records(mir).into_iter().collect();
    spreads
        .into_iter()
        .map(|spread| {
            let keeps_extras = record_name(&mir.types, spread.read.ty)
                .is_some_and(|record| extras.contains(&record));
            match spread.read.taking {
                Taking::Fields if keeps_extras => SpreadRead {
                    taking: Taking::Object,
                    ..spread.read
                },
                Taking::Fields | Taking::Object | Taking::Merge => spread.read,
            }
        })
        .collect()
}

/// The stores of the program.
struct Stores<'mir> {
    /// What each statement may do.
    analysis: Analysis<'mir>,
    /// Every one the program makes.
    all: RecordStores,
    /// The records that may be one object.
    objects: Objects,
}

impl Stores<'_> {
    /// Whether what runs between `spread` and the building of its literal may store
    /// into its object.
    fn may_reach(&self, spread: &Spread) -> bool {
        let key = spread.read.body;
        let mut bodies = self.analysis.bodies.iter();
        let Some(body) = bodies.find(|body| BodyOwner::from(body.key) == key) else {
            return false;
        };
        spread.acting.iter().any(|site| {
            let (statement, terminator) = body.at(*site);
            let own = self.analysis.own_store(body, statement, terminator);
            let called = self
                .analysis
                .stores_of_called_code(body, statement, terminator, &self.all);
            let is_new = own.is_into_made(body, |made| spread.between.contains(&made));
            (!is_new && self.reach(&own.stores, spread.read.ty))
                || self.reach(&called, spread.read.ty)
                || (self.may_be_list(spread.read.ty)
                    && !self
                        .analysis
                        .site_effect(Frame::root(body), statement, terminator)
                        .is_empty())
        })
    }

    /// Whether one of `stores` may be into an object of type `ty`.
    fn reach(&self, stores: &RecordStores, ty: TypeId) -> bool {
        let types = &self.analysis.mir.types;
        let held = peel_optional(types, ty).0;
        if let Some(Type::Union(arms)) = types.get(held) {
            return arms.iter().any(|arm| self.reach(stores, *arm));
        }
        // Any other object may be a view of a record.
        record_name(types, held).map_or_else(
            || !stores.is_empty(),
            |record| stores.may_reach(record, &self.objects),
        )
    }

    /// Whether a value of type `ty` may be a list, whose writes are no store.
    fn may_be_list(&self, ty: TypeId) -> bool {
        let types = &self.analysis.mir.types;
        match types.get(peel_optional(types, ty).0) {
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.may_be_list(*arm)),
            held => matches!(
                held,
                Some(Type::Unknown | Type::TypeParam { .. } | Type::List(_))
            ),
        }
    }
}

/// The spreads in the literals of `body`.
fn spreads_of(mir: &Mir, body: MirBody<'_>) -> Vec<Spread> {
    let mut found = Vec::new();
    let mut uses = None;
    for_each_site(body.blocks, |built, statement, terminator| {
        let Some(value) = site_value(statement, terminator) else {
            return;
        };
        for (source, spread_as, is_followed) in sources_of(value) {
            let Some(ty) = body.local_decl(source).map(|decl| decl.ty) else {
                continue;
            };
            let Some(bound) = binding(body.blocks, source) else {
                continue;
            };
            // A field of a generic record has the type its arguments give it.
            let is_generic = record_name(&mir.types, ty)
                .and_then(|record| mir.interface_named(record))
                .is_none_or(|declared| !declared.type_params.is_empty());
            let taking = match spread_as {
                Taking::Fields if is_generic => Taking::Object,
                Taking::Fields | Taking::Object | Taking::Merge => spread_as,
            };
            let is_own = uses
                .get_or_insert_with(|| Uses::of(body.blocks))
                .is_own_copy(source);
            let between = sites_between(body.blocks, bound, built);
            let acting = between
                .iter()
                .copied()
                .filter(|site| !is_own && may_store_or_run(body.blocks, *site))
                .collect();
            found.push(Spread {
                read: SpreadRead {
                    body: body.owner,
                    bound,
                    source,
                    ty,
                    taking,
                    is_first: false,
                },
                is_followed,
                is_own,
                between,
                acting,
            });
        }
    });
    found
}

/// An object that a literal spreads: its local, how its properties are taken, and
/// whether another property follows.
type SpreadObject = (LocalId, Taking, bool);

/// The objects that `value` spreads, if it builds a literal with a spread.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations that build a literal with a spread are listed"
)]
fn sources_of(value: &Rvalue) -> Vec<SpreadObject> {
    match value {
        Rvalue::RecordSpread {
            copies,
            sources,
            written,
            ..
        } => {
            let spreads = written
                .iter()
                .enumerate()
                .filter(|(_, name)| name.is_none());
            sources
                .iter()
                .zip(spreads)
                .filter_map(|(source, (at, _))| {
                    let local = source.local()?;
                    let may_lack = copies.iter().any(|(_, from)| from.local() == Some(local));
                    let taking = if may_lack {
                        Taking::Object
                    } else {
                        Taking::Fields
                    };
                    Some((local, taking, written.len() > at.saturating_add(1)))
                })
                .collect()
        }
        // The last source is merged right after it is evaluated.
        Rvalue::DictAssign {
            sources,
            merge: RecordMerge::Literal { own },
            ..
        } => sources
            .split_last()
            .map_or(&[][..], |(_, followed)| followed)
            .iter()
            .enumerate()
            .filter(|(at, _)| !own.contains(at))
            .filter_map(|(_, source)| Some((source.local()?, Taking::Merge, true)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Counts one more for `local`.
fn count(counts: &mut HashMap<LocalId, usize>, local: LocalId) {
    let counted = counts.entry(local).or_default();
    *counted = counted.saturating_add(1);
}

/// What the statements of a body do with each local.
#[derive(Default)]
struct Uses {
    /// How often it is set.
    sets: HashMap<LocalId, usize>,
    /// How often its value is handed on.
    hands_on: HashMap<LocalId, usize>,
    /// The locals set to another one.
    names: HashMap<LocalId, LocalId>,
    /// Those set to a copy of an object: its values, not its getters.
    copies: HashSet<LocalId>,
}

impl Uses {
    /// Those of the body with `blocks`.
    fn of(blocks: &[BasicBlock]) -> Self {
        let mut uses = Self::default();
        for_each_site(blocks, |_, statement, terminator| {
            let value = site_value(statement, terminator);
            // Taking a key out of an object hands it to no one.
            let emptied = match value {
                Some(Rvalue::DictRemoveKey { dict, .. }) => dict.local(),
                _ => None,
            };
            let mut hand_on = |local: LocalId| {
                if emptied != Some(local) {
                    count(&mut uses.hands_on, local);
                }
            };
            if let Some(stated) = statement {
                stated.reads(|read| match read {
                    Read::Base(local) => hand_on(local),
                    Read::Operand(operand) => operand.local().into_iter().for_each(&mut hand_on),
                });
            }
            if let Some(end) = terminator {
                end.reads(|operand| operand.local().into_iter().for_each(&mut hand_on));
            }
            let set = statement
                .and_then(Statement::defs)
                .or_else(|| terminator.and_then(Terminator::defs));
            if let Some(local) = set {
                count(&mut uses.sets, local);
                match value {
                    Some(Rvalue::Use(from)) => {
                        uses.names.extend(from.local().map(|named| (local, named)));
                    }
                    Some(Rvalue::DictCopy { .. }) => {
                        uses.copies.insert(local);
                    }
                    _ => {}
                }
            }
        });
        uses
    }

    /// Whether the object in `local` is a copy that the body made and only ever
    /// handed on to `local`, and from there once: nothing else can store into it.
    fn is_own_copy(&self, mut local: LocalId) -> bool {
        let is_once =
            |counts: &HashMap<LocalId, usize>, of: LocalId| counts.get(&of).copied() == Some(1);
        while is_once(&self.sets, local) && is_once(&self.hands_on, local) {
            if self.copies.contains(&local) {
                return true;
            }
            let Some(from) = self.names.get(&local) else {
                return false;
            };
            local = *from;
        }
        false
    }
}

/// The class or interface that `ty` names.
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
pub(crate) fn record_name(types: &TypeInterner, ty: TypeId) -> Option<Symbol> {
    match types.get(peel_optional(types, ty).0) {
        Some(Type::Class { name, .. }) => Some(*name),
        _ => None,
    }
}

/// The statement that binds `local`, which is bound once.
fn binding(blocks: &[BasicBlock], local: LocalId) -> Option<Site> {
    let mut bound = None;
    for_each_site(blocks, |site, statement, _| {
        if statement.and_then(Statement::defs) == Some(local) {
            bound = Some(site);
        }
    });
    bound
}

/// Whether the statement or the terminator at `at` may store into an object or run
/// program code. Most only read or compute.
fn may_store_or_run(blocks: &[BasicBlock], at: Site) -> bool {
    let mut found = false;
    for_each_site(blocks, |site, statement, terminator| {
        found |= site == at
            && (matches!(
                statement,
                Some(Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. })
            ) || matches!(
                terminator,
                Some(Terminator::Call { .. } | Terminator::Await { .. })
            ) || site_value(statement, terminator).is_some_and(|value| {
                value.mutated_receiver().is_some() || !matches!(Runs::by(value), Runs::Nothing)
            }));
    });
    found
}

/// The sites that may run after `from` and before `to`, which `from` comes before
/// on every path.
fn sites_between(blocks: &[BasicBlock], from: Site, to: Site) -> Vec<Site> {
    let position = |block: u32| usize::try_from(block).unwrap_or(usize::MAX);
    let (first, last) = (position(from.0), position(to.0));
    let whole = if first == last {
        Vec::new()
    } else {
        FlowGraph::with_yields(blocks, first).between(first, last)
    };
    let mut sites = Vec::new();
    for_each_site(blocks, |site, _, _| {
        let follows = site.0 == from.0 && site.1 > from.1;
        let precedes = site.0 == to.0 && site.1 < to.1;
        let is_between = if first == last {
            follows && precedes
        } else {
            follows || precedes || whole.contains(&position(site.0))
        };
        if is_between && site != to {
            sites.push(site);
        }
    });
    sites
}

#[cfg(test)]
mod tests {
    //! A spread is read first only where something may store into its object.

    use crate::test_programs::lowered;
    use crate::{Mir, Operand, Place, Rvalue, Statement};

    /// Whether the literal in `g` takes a property before it is built: it merges or
    /// copies in two steps, or reads no field itself.
    fn reads_first(mir: &Mir) -> bool {
        let literals: Vec<&Rvalue> = mir
            .functions
            .iter()
            .filter(|function| mir.symbols.get(function.name) == Some("g"))
            .flat_map(|function| &function.blocks)
            .flat_map(|block| &block.statements)
            .filter_map(Statement::value)
            .filter(|value| {
                matches!(
                    value,
                    Rvalue::DictAssign { .. } | Rvalue::RecordSpread { .. }
                )
            })
            .collect();
        let reads_field = |operand: &Operand| matches!(operand.place(), Some(Place::Field { .. }));
        literals.len() > 1
            || literals.iter().any(|value| {
                matches!(value, Rvalue::RecordSpread { entries, .. }
                    if !entries.iter().any(|(_, entry)| reads_field(entry)))
            })
    }

    #[test]
    fn a_spread_is_read_first_where_its_object_may_be_stored_into() -> Result<(), String> {
        let types = "interface One { n: number; s: string }\n\
             interface Far { z: number }\n";
        for (program, first) in [
            // The call stores into the type, or calls what does.
            (
                "function f(o: One): number { o.s = 'b'; return 1; }\n\
                 export function g(v: One): One { return { ...v, n: f(v) }; }",
                true,
            ),
            (
                "function h(o: One): void { o.s = 'b'; }\n\
                 function f(o: One): number { h(o); return 1; }\n\
                 export function g(v: One): One { return { ...v, n: f(v) }; }",
                true,
            ),
            // The code that runs has no name here.
            (
                "export function w(o: One): void { o.s = 'b'; }\n\
                 export function g(v: One, f: () => number): One { return { ...v, n: f() }; }",
                true,
            ),
            // A value without a type may be any object, a list too.
            (
                "function f(o: One): number { o.s = 'b'; return 1; }\n\
                 export function g(v: any, o: One): any { return { ...v, n: f(o) }; }",
                true,
            ),
            (
                "function f(o: number[]): number { return o.push(1); }\n\
                 export function g(v: any, o: number[]): any { return { ...v, n: f(o) }; }",
                true,
            ),
            // A getter runs before the call, and where its property is replaced.
            (
                "const got: One = { n: 1, get s() { return 'b'; } };\n\
                 export function g(v: One): One { return { ...v, s: 'c' }; }",
                true,
            ),
            // Nothing is stored, or into no object that is this one.
            (
                "function f(o: One): number { return o.n + 1; }\n\
                 export function g(v: One): One { return { ...v, n: f(v) }; }",
                false,
            ),
            (
                "function f(o: Far): number { o.z = 5; return 1; }\n\
                 export function g(v: One, w: Far): One { return { ...v, n: f(w) }; }",
                false,
            ),
            // What the call stores into is its own.
            (
                "function f(o: Record<string, unknown>, k: string): any {\n\
                   const { [k]: gone, ...rest } = o;\n\
                   return { ...rest, k: gone };\n\
                 }\n\
                 export function g(v: any, k: string): any { return { ...v, n: f(v, k) }; }",
                false,
            ),
            // Nothing else holds the copy that the rest pattern made.
            (
                "export function g(v: any, k: string, f: () => number): any {\n\
                   const { [k]: gone, ...rest } = v as Record<string, unknown>;\n\
                   return { ...rest, k: f() };\n\
                 }",
                false,
            ),
            (
                "export function g(v: any, k: string): any {\n\
                   const { [k]: gone, ...rest } = v as Record<string, unknown>;\n\
                   const f = (): number => { rest.c = 9; return 1; };\n\
                   return { ...rest, k: f() };\n\
                 }",
                true,
            ),
            // The getter of a class is its prototype's.
            (
                "class Got { n = 1; get s(): string { return 'b'; } }\n\
                 export const got: One = new Got();\n\
                 export function g(v: One): One { return { ...v, s: 'c' }; }",
                false,
            ),
            // The spread is last.
            (
                "function f(o: One): number { o.s = 'b'; return 1; }\n\
                 export function g(v: One): One { return { n: f(v), ...v }; }",
                false,
            ),
        ] {
            let mir = lowered(&format!("{types}{program}\n"))?;
            if reads_first(&mir) != first {
                return Err(format!("{mir:?}: {program}"));
            }
        }
        Ok(())
    }
}
