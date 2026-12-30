//! The fields a constructor stores before anything else can see `this`.
//!
//! Lowering makes the instance first and stores into it. The stores that every
//! way takes before `this` is first used for anything else are the fields of a
//! struct literal, which then stands where `this` is first used:
//!
//! ```text
//! %0 = struct Q {}                %3 = move %1
//! %0.h = move %1            =>    %0 = struct Q { h: move %3 }
//! %2 = call look(copy %0)         %2 = call look(copy %0)
//! ```
//!
//! Requirements. Before the literal nothing reads `this`: a store whose value
//! reads it, a call it is handed to, a closure that captures it and the return are
//! uses. The literal runs once, so it is on no loop, and no store before it can
//! run after it. A field is settled when definite assignment finds it stored on
//! every way to that point; each stored value still is evaluated where it was.

use std::collections::{BTreeMap, HashMap, HashSet};

use smelt_hir::{Symbol, TypeId};

use crate::definite_assignment::{DefiniteAssignment, Point};
use crate::flow_graph::{Dominators, FlowGraph};
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, FuncId, HirOrigin, LocalDecl, LocalId, LocalInit,
    LocalKind, Mir, MirFunction, Operand, Place, Rvalue, Statement, Terminator,
};

use super::super::super::LoweringFacts;
use super::defaults::RecordDefaults;

/// The local lowering keeps `this` in.
const THIS: LocalId = LocalId(0);

/// A statement of a body: its block, and its position there (the statement count
/// for the terminator).
type Position = (usize, usize);

/// A constructor whose stores before the first other use of `this` are known.
struct Construction {
    /// Where the instance is made.
    made: Position,
    /// Where `this` is first used for anything but a store.
    used: Position,
    /// The stores before that, by field.
    stores: BTreeMap<Position, Symbol>,
    /// The fields stored on every way to `used`.
    settled: HashSet<Symbol>,
}

/// A class and the fields its constructor settles.
type SettledClass = (Symbol, HashSet<Symbol>);

/// A step of a constructor.
#[derive(Clone, Copy)]
enum Step<'mir> {
    /// One of its statements.
    Statement(&'mir Statement),
    /// The end of a block.
    End(&'mir Terminator),
}

impl Step<'_> {
    /// Whether it names `this`.
    fn names_this(self) -> bool {
        match self {
            Self::Statement(own) => own.reads_local(THIS) || own.defs() == Some(THIS),
            Self::End(own) => own.reads_local(THIS) || own.defs() == Some(THIS),
        }
    }
}

/// Whether a step that names `this` is no use of it.
type NoUse<'mir> = &'mir dyn Fn(Step<'_>) -> bool;

/// The class `function` constructs and the fields its constructor settles;
/// `None` for a function that is no constructor.
pub(super) fn settled_fields(mir: &Mir, function: &MirFunction) -> Option<SettledClass> {
    settled_before(mir, function, &|_| false)
}

/// [`settled_fields`] of the finished program, where what only builds the object
/// further ([`only_builds`]) does not count as a use of it.
#[expect(
    clippy::redundant_pub_crate,
    reason = "for an analysis of the finished program, and for no other crate"
)]
pub(crate) fn fields_set_before_a_read(mir: &Mir, function: &MirFunction) -> Option<SettledClass> {
    settled_before(mir, function, &|step| only_builds(mir, function, step))
}

/// Whether `step` of the constructor `function` names `this` and looks at nothing in it:
/// a check whether the object may be changed, or `super(..)` where the base constructor
/// only stores its own fields.
fn only_builds(mir: &Mir, function: &MirFunction, step: Step<'_>) -> bool {
    match step {
        Step::End(Terminator::Call { callee, args, .. }) => match callee {
            Callee::Op(value, _) => matches!(**value, Rvalue::ObjectIntegrityGuard { .. }),
            Callee::BaseInit(base) => {
                let mut given = args.iter().skip(1);
                given.all(|value| !value.reads_local(THIS)) && only_stores(mir, *base)
            }
            Callee::Static(..) | Callee::Indirect(_) | Callee::Builtin(_) => false,
        },
        // `this` is what the base constructor gives back.
        Step::Statement(Statement::AssignPlace {
            place: Place::Local(THIS),
            value: Rvalue::Use(given),
        }) => function.blocks.iter().any(|block| {
            matches!(
                &block.terminator,
                Some(Terminator::Call { callee: Callee::BaseInit(_), dest, .. })
                    if given.local() == Some(*dest)
            )
        }),
        Step::Statement(_) | Step::End(_) => false,
    }
}

/// Whether the constructor `base` does nothing with `this` but store its fields.
fn only_stores(mir: &Mir, base: FuncId) -> bool {
    let Some(function) = mir.function(base) else {
        return false;
    };
    let HirOrigin::ClassConstructor { class, .. } = function.origin else {
        return false;
    };
    let own = own_fields(mir, class);
    let is_quiet = |step: Step<'_>| {
        let builds = match step {
            Step::Statement(statement) => {
                own_store(statement, &own).is_some() || makes_this(statement)
            }
            Step::End(Terminator::Return(given)) => given.local() == Some(THIS),
            Step::End(_) => false,
        };
        !step.names_this() || builds || only_builds(mir, function, step)
    };
    function.blocks.iter().all(|block| {
        block.statements.iter().map(Step::Statement).all(is_quiet)
            && block.terminator.iter().map(Step::End).all(is_quiet)
    })
}

/// The fields that `class` declares itself.
fn own_fields(mir: &Mir, class: Symbol) -> HashSet<Symbol> {
    let declared = mir.class_named(class).into_iter();
    let fields = declared.flat_map(|own| &own.fields);
    fields.map(|field| field.name).collect()
}

/// Whether `statement` makes the instance, with nothing in it.
const fn makes_this(statement: &Statement) -> bool {
    matches!(statement, Statement::Assign { dest: THIS, value: Rvalue::Struct { fields, .. } } if fields.is_empty())
}

/// The fields that `function` stores before the first use of `this`.
fn settled_before(mir: &Mir, function: &MirFunction, is_no_use: NoUse<'_>) -> Option<SettledClass> {
    let HirOrigin::ClassConstructor { class, .. } = function.origin else {
        return None;
    };
    let known = construction(mir, class, function, is_no_use);
    Some((class, known.map_or_default(|found| found.settled)))
}

/// Puts the settled fields of a constructor in the struct literal, where one of
/// them would otherwise start as a made-up instance of a record.
///
/// A constructor that a subclass runs over its own instance keeps its stores: it
/// has no literal of its own there. So does one that stores a field on some ways
/// only, since a literal says what every way stores.
///
/// # Errors
///
/// A constructor has more locals than an id can name.
pub(super) fn settle_literals(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
    defaults: &RecordDefaults,
    settled: &HashMap<Symbol, HashSet<Symbol>>,
) -> Result<(), String> {
    let initializers = base_initializers(mir);
    let mut moved = Vec::new();
    for (at, function) in mir.functions.iter().enumerate() {
        let HirOrigin::ClassConstructor { class, .. } = function.origin else {
            continue;
        };
        if initializers.contains(&function.id) || settled.get(&class).is_none_or(HashSet::is_empty)
        {
            continue;
        }
        let Some(declared) = mir.class_named(class) else {
            continue;
        };
        let fields: Vec<(Symbol, TypeId)> = declared
            .fields
            .iter()
            .map(|field| (field.name, field.ty))
            .collect();
        let Some(found) = construction(mir, class, function, &|_| false) else {
            continue;
        };
        let whole = found
            .stores
            .values()
            .all(|field| found.settled.contains(field));
        let made_up = fields.iter().any(|(name, ty)| {
            found.settled.contains(name) && !defaults.made_by(mir, *ty).is_empty()
        });
        if whole && made_up {
            moved.push((at, class, fields, found));
        }
    }
    for (at, class, fields, found) in moved {
        let Some(function) = mir.functions.get_mut(at) else {
            continue;
        };
        let owner = BodyOwner::Function(function.id);
        let mut values = Vec::new();
        for (name, ty) in fields {
            if found.settled.contains(&name) {
                values.push((name, field_local(&mut function.locals, ty)?));
            }
        }
        keep_stores_in(&mut function.blocks, &found.stores, &values);
        let literal = Statement::Assign {
            dest: THIS,
            value: Rvalue::Struct {
                class,
                fields: values
                    .iter()
                    .map(|(name, value)| (*name, Operand::Move(Place::Local(*value))))
                    .collect(),
            },
        };
        let mut marks = facts.handler_marks.get_mut(&owner);
        // The later position first, so the earlier one still says where it is.
        for ((block, position), statement) in [(found.used, Some(literal)), (found.made, None)] {
            let Some(statements) = function.blocks.get_mut(block).map(|b| &mut b.statements) else {
                continue;
            };
            let id = BlockId(u32::try_from(block).map_err(|error| error.to_string())?);
            if let Some(added) = statement {
                statements.insert(position, added);
                if let Some(known) = marks.as_mut() {
                    known.inserted(id, position);
                }
            } else {
                statements.remove(position);
                if let Some(known) = marks.as_mut() {
                    known.removed(id, position);
                }
            }
        }
    }
    Ok(())
}

/// The constructors some derived constructor runs over its own instance.
fn base_initializers(mir: &Mir) -> HashSet<FuncId> {
    let blocks = mir.bodies().flat_map(|body| body.blocks);
    blocks
        .filter_map(|block| match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::BaseInit(base),
                ..
            }) => Some(*base),
            _ => None,
        })
        .collect()
}

/// A temporary for a field of type `ty`.
fn field_local(locals: &mut Vec<LocalDecl>, ty: TypeId) -> Result<LocalId, String> {
    let span = locals
        .first()
        .ok_or_else(|| "a constructor has no `this`".to_owned())?
        .span;
    super::super::checked_reads::push_temp(locals, ty, span)
}

/// Makes each of `stores` an assignment to the local `values` names for its field.
fn keep_stores_in(
    blocks: &mut [BasicBlock],
    stores: &BTreeMap<Position, Symbol>,
    values: &[(Symbol, LocalId)],
) {
    for ((block, position), field) in stores {
        let statement = blocks
            .get_mut(*block)
            .and_then(|found| found.statements.get_mut(*position));
        let local = values.iter().find(|(name, _)| name == field);
        if let (Some(store), Some((_, dest))) = (statement, local)
            && let Statement::AssignPlace { value, .. } = store
        {
            let stored = std::mem::replace(value, Rvalue::List(Vec::new()));
            *store = Statement::Assign {
                dest: *dest,
                value: stored,
            };
        }
    }
}

/// Finds the first use of `this` in the constructor `function` of `class` that is
/// no store of a field, and what is stored before it. `None` when `this` is not
/// made by an empty literal on entry.
fn construction(
    mir: &Mir,
    class: Symbol,
    function: &MirFunction,
    is_no_use: NoUse<'_>,
) -> Option<Construction> {
    let entry = function.entry.index();
    let first = &function.blocks.get(entry)?.statements;
    let made = first.iter().position(makes_this)?;
    let own = own_fields(mir, class);
    let is_use = |step: Step<'_>| step.names_this() && !is_no_use(step);
    let mut stores = BTreeMap::new();
    let mut uses = Vec::new();
    for (block, found) in function.blocks.iter().enumerate() {
        for (position, statement) in found.statements.iter().enumerate() {
            if (block, position) == (entry, made) {
                continue;
            }
            if let Some(field) = own_store(statement, &own) {
                stores.insert((block, position), field);
            } else if is_use(Step::Statement(statement)) {
                uses.push((block, position));
            }
        }
        if found.terminator.iter().map(Step::End).any(is_use) {
            uses.push((block, found.statements.len()));
        }
    }
    let graph = FlowGraph::with_yields(&function.blocks, entry);
    let dominators = graph.dominators();
    let used = first_use(function, &graph, &dominators, &uses, &stores)?;
    if used.0 == entry && used.1 <= made {
        return None;
    }
    stores.retain(|at, _| comes_before(&dominators, *at, used));
    let settled = stored_on_every_way(function, used, &stores)?;
    Some(Construction {
        made: (entry, made),
        used,
        stores,
        settled,
    })
}

/// The field of `this` that `statement` stores, when that is all it does with
/// `this` and the field is one of the class's `own`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other statement is a use of `this`"
)]
fn own_store(statement: &Statement, own: &HashSet<Symbol>) -> Option<Symbol> {
    match statement {
        Statement::AssignPlace {
            place: Place::Field { base: THIS, field },
            value,
        } if own.contains(field) => {
            let mut reads_this = false;
            value.read_locals(&mut |local| reads_this |= local == THIS);
            (!reads_this).then_some(*field)
        }
        _ => None,
    }
}

/// The closest position every way to one of `uses` passes, once at most, with no
/// store reached both through it and around it.
fn first_use(
    function: &MirFunction,
    graph: &FlowGraph,
    dominators: &Dominators,
    uses: &[Position],
    stores: &BTreeMap<Position, Symbol>,
) -> Option<Position> {
    let reached = uses
        .iter()
        .filter(|(block, _)| dominators.reached(*block))
        .copied();
    let mut block = dominators.closest_common(reached.clone().map(|(block, _)| block))?;
    let cyclic = graph.on_cycle();
    loop {
        let after = graph.post_order([block]);
        let both = stores
            .keys()
            .any(|(store, _)| after.contains(store) && !dominators.dominates(block, *store));
        if !both && !cyclic.get(block).copied().unwrap_or(false) {
            break;
        }
        block = dominators.immediate(block)?;
    }
    let first = reached.filter(|(found, _)| *found == block).min();
    first.or_else(|| Some((block, function.blocks.get(block)?.statements.len())))
}

/// Whether the store at `store` runs before `used`, given that no store runs on
/// both sides of it.
fn comes_before(dominators: &Dominators, store: Position, used: Position) -> bool {
    if store.0 == used.0 {
        store.1 < used.1
    } else {
        dominators.reached(store.0) && !dominators.dominates(used.0, store.0)
    }
}

/// The fields of `stores` that every way to `used` stores: definite assignment
/// with one more local for each field.
fn stored_on_every_way(
    function: &MirFunction,
    used: Position,
    stores: &BTreeMap<Position, Symbol>,
) -> Option<HashSet<Symbol>> {
    let mut locals = function.locals.clone();
    let mut values: Vec<(Symbol, LocalId)> = Vec::new();
    for field in stores.values() {
        if !values.iter().any(|(known, _)| known == field) {
            let first = locals.first()?.clone();
            let local = LocalId(u32::try_from(locals.len()).ok()?);
            locals.push(LocalDecl {
                kind: LocalKind::Temp,
                init: LocalInit::Definite,
                ..first
            });
            values.push((*field, local));
        }
    }
    let mut blocks = function.blocks.clone();
    keep_stores_in(&mut blocks, stores, &values);
    let entry = function.params.iter().copied();
    let analysis = DefiniteAssignment::of_blocks(&blocks, function.entry, entry);
    let mut settled = None;
    analysis.walk_blocks(&blocks, |point, state| {
        let at = match point {
            Point::Statement { block, index, .. } => (block.index(), index),
            Point::Terminator { block, .. } => {
                let count = blocks.get(block.index()).map_or(0, |b| b.statements.len());
                (block.index(), count)
            }
        };
        if at == used {
            let known = values.iter().filter(|(_, value)| state.is_assigned(*value));
            settled = Some(known.map(|(field, _)| *field).collect());
        }
    });
    settled
}
