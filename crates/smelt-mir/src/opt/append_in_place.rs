//! Text appends in place.
//!
//! `place += piece` on a string reads the old text, builds the new one and
//! stores it:
//!
//! ```text
//! %2 = copy %0.text + copy %1
//! %0.text = move %2
//! ```
//!
//! While the new text is built the place still holds the old one, so the buffer
//! has two owners and every append copies it: a loop that fills a field, a
//! captured variable or a module variable is quadratic. A hand-written port
//! writes `self.text.push_str(piece)`. This pass gives the append a shape the
//! backend can write that way: the store of a concatenation whose left side
//! reads the very place it stores into,
//!
//! ```text
//! %0.text = copy %0.text + copy %1
//! ```
//!
//! and [`Rvalue::GlobalTextPush`] for a module variable.
//!
//! # When the old text was read earlier
//!
//! JavaScript and Python read the left side of `s += f()` before they call `f`,
//! which may read or change `s`. Lowering keeps that read in a temporary:
//!
//! ```text
//! %3 = copy %0.text          // the old text
//! %4 = call f()
//! %5 = move %3 + move %4
//! %0.text = move %5
//! ```
//!
//! The result is the old text and the piece, whatever `f` stored meanwhile, so
//! the pair becomes
//!
//! ```text
//! %0.text = move %3
//! %0.text = copy %0.text + move %4
//! ```
//!
//! or, when no statement runs in between, only the second line.
//!
//! The first store releases what the place held. If that was still the old text,
//! the temporary's handle is the last one but any the program itself kept.
//!
//! # Who else sees the old text
//!
//! Nobody may see it change. That is a condition on the run and not on the
//! program text, and it is tested there: a `JsString` handle appends in place
//! only when it is the buffer's one owner and copies the buffer first otherwise
//! (`JsString::push_str`), and a Python string is a Rust `String`, which has one
//! owner. So `const old = s; s += "x"` keeps `old`, and no aliasing has to be
//! proved here.
//!
//! # Correctness
//!
//! A concatenation `t = left + piece` followed at once by the store of `t` is
//! rewritten only when every guard holds:
//!
//! * `t` is a compiler temporary defined once and read once, by the store.
//! * `t` and the place have the same string type, so no conversion is dropped.
//! * The place is a stored field of a record (no accessor, whose setter would run
//!   twice, and no statics frame, whose write shadows an inherited static), a
//!   local, or a module variable whose store is read by nobody.
//! * `left` is a copy of the place itself, or a temporary read once whose one
//!   definition is such a copy.
//! * A piece added after the first store (every piece in the second case, and
//!   every piece but the first of a chain `place + a + b`) is a constant or
//!   another local: a piece that reads the place would see the store in front of
//!   it.
//!
//! Behaviour requirement: unchanged. Type-preservation requirement: unchanged;
//! no local or place changes its type.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, Span, Symbol, Type, TypeId};

use super::Pass;
use crate::{
    BasicBlock, Body, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place, Rvalue,
    Statement,
};

/// The pass that makes text appends in place; see the module docs.
#[derive(Debug, Default)]
pub struct AppendInPlace;

impl Pass for AppendInPlace {
    /// Applies the pass to every function and closure body of `mir`, returning
    /// true if it was modified.
    fn run(&self, mir: &mut Mir) -> bool {
        let slots = TextSlots::of(mir);
        let mut changed = false;
        for function in &mut mir.functions {
            changed |= append_in_body(&mut function.locals, &mut function.blocks, &slots);
        }
        for closure in &mut mir.closures {
            changed |= append_in_body(&mut closure.locals, &mut closure.blocks, &slots);
        }
        changed
    }
}

/// A field, by its record and its name.
type FieldKey = (Symbol, Symbol);

/// The string-typed storage a text append can write.
struct TextSlots {
    /// The types that are strings.
    text_types: HashSet<TypeId>,
    /// The record each record type names.
    records: HashMap<TypeId, Symbol>,
    /// Every stored field of a record whose type is a string, with that type.
    fields: HashMap<FieldKey, TypeId>,
    /// The type of each module variable that holds a string.
    globals: HashMap<u32, TypeId>,
    /// The type of a statement that produces no value.
    unit: TypeId,
}

impl TextSlots {
    /// The string storage `mir` declares.
    fn of(mir: &mut Mir) -> Self {
        let unit = mir.types.intern(Type::UNDEFINED);
        let mut text_types = HashSet::new();
        let mut records = HashMap::new();
        for (index, ty) in mir.types.all().iter().enumerate() {
            let Ok(id) = u32::try_from(index).map(TypeId) else {
                continue;
            };
            if ty.is_text() {
                text_types.insert(id);
            } else if let Type::Class { name, .. } = ty {
                records.insert(id, *name);
            }
        }
        let accessor_of = |record: Symbol, field: Symbol| {
            mir.accessor_fields.contains(&(record, field))
                || mir.class_named(record).is_some_and(|class| {
                    class
                        .descriptors
                        .iter()
                        .any(|descriptor| descriptor.name == field)
                })
        };
        let mut fields = HashMap::new();
        for class in &mir.classes {
            let chain: Vec<_> = mir
                .class_mro(class.name)
                .into_iter()
                .filter_map(|name| mir.class_named(name))
                .collect();
            if chain.iter().any(|level| level.statics_of.is_some()) {
                continue;
            }
            for field in chain.iter().flat_map(|level| &level.fields) {
                if text_types.contains(&field.ty)
                    && !chain
                        .iter()
                        .any(|level| accessor_of(level.name, field.name))
                {
                    // The class's own declaration comes first.
                    fields.entry((class.name, field.name)).or_insert(field.ty);
                }
            }
        }
        // An interface value can be backed by another record, whose accessor its
        // field then is: such a name is left alone in every interface.
        let accessors: HashSet<Symbol> = mir
            .classes
            .iter()
            .flat_map(|class| &class.descriptors)
            .map(|descriptor| descriptor.name)
            .chain(mir.accessor_fields.iter().map(|(_, field)| *field))
            .collect();
        for interface in &mir.interfaces {
            for field in &interface.fields {
                if text_types.contains(&field.ty) && !accessors.contains(&field.name) {
                    fields.insert((interface.name, field.name), field.ty);
                }
            }
        }
        let globals = mir
            .globals
            .iter()
            .enumerate()
            .filter(|(_, global)| text_types.contains(&global.ty))
            .filter_map(|(index, global)| Some((u32::try_from(index).ok()?, global.ty)))
            .collect();
        Self {
            text_types,
            records,
            fields,
            globals,
            unit,
        }
    }

    /// The string type of the storage `slot`, or `None` when an append cannot
    /// write it.
    fn ty(&self, body: Body<'_>, slot: &Slot) -> Option<TypeId> {
        match slot {
            Slot::Global(global) => self.globals.get(global).copied(),
            Slot::Place(Place::Local(local)) => {
                let decl = body.local_decl(*local)?;
                (matches!(decl.init, LocalInit::Definite) && self.text_types.contains(&decl.ty))
                    .then_some(decl.ty)
            }
            Slot::Place(Place::Field { base, field }) => {
                let record = self.records.get(&body.local_decl(*base)?.ty)?;
                self.fields.get(&(*record, *field)).copied()
            }
            Slot::Place(Place::Index { .. } | Place::Global { .. }) => None,
        }
    }
}

/// Where an append stores.
#[derive(Debug, Clone, PartialEq)]
enum Slot {
    /// A local or a field.
    Place(Place),
    /// A module variable.
    Global(u32),
}

impl Slot {
    /// Whether `rvalue` reads exactly the whole value of this slot.
    fn is_read_by(&self, rvalue: &Rvalue) -> bool {
        match (self, rvalue) {
            (Self::Place(place), Rvalue::Use(Operand::Copy(read))) => read == place,
            (Self::Global(slot), Rvalue::GlobalGet { global }) => global == slot,
            _ => false,
        }
    }

    /// Whether `piece` reads the same before and after a store to this slot.
    fn leaves(&self, piece: &Operand) -> bool {
        match piece {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                *self != Self::Place(Place::Local(*local))
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        }
    }

    /// The statement storing `value` here. `unit` declares a temporary of the
    /// statement-only type: a module variable's store must leave no second
    /// handle of the text in a local.
    fn store(&self, value: Operand, unit: impl FnOnce() -> LocalId) -> Statement {
        match self {
            Self::Place(place) => Statement::AssignPlace {
                place: place.clone(),
                value: Rvalue::Use(value),
            },
            Self::Global(global) => Statement::Assign {
                dest: unit(),
                value: Rvalue::GlobalSet {
                    global: *global,
                    value,
                },
            },
        }
    }

    /// The statement adding `piece` at the end of the text held here; `unit` as
    /// for [`Self::store`].
    fn append(&self, piece: Operand, unit: impl FnOnce() -> LocalId) -> Statement {
        match self {
            Self::Place(place) => Statement::AssignPlace {
                place: place.clone(),
                value: Rvalue::Binary {
                    op: BinOp::Add,
                    lhs: Operand::Copy(place.clone()),
                    rhs: piece,
                },
            },
            Self::Global(global) => Statement::Assign {
                dest: unit(),
                value: Rvalue::GlobalTextPush {
                    global: *global,
                    piece,
                },
            },
        }
    }
}

/// What one body's statements say about its temporaries.
struct BodyFacts {
    /// Temporaries assigned once and read once.
    single_use: HashSet<LocalId>,
    /// How often each local is read.
    reads: HashMap<LocalId, usize>,
    /// The whole-value read each single-use temporary is defined by.
    snapshots: HashMap<LocalId, Rvalue>,
}

impl BodyFacts {
    /// The facts of `body`.
    fn of(body: Body<'_>) -> Self {
        let single_use = body.single_use_temps();
        let snapshots = body
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| {
                let Statement::Assign {
                    dest,
                    value: value @ (Rvalue::Use(Operand::Copy(_)) | Rvalue::GlobalGet { .. }),
                } = statement
                else {
                    return None;
                };
                single_use.contains(dest).then(|| (*dest, value.clone()))
            })
            .collect();
        Self {
            single_use,
            reads: body.read_counts(),
            snapshots,
        }
    }

    /// The single-use temporary `operand` reads, if it is one.
    fn single_use_read(&self, operand: &Operand) -> Option<LocalId> {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
        else {
            return None;
        };
        self.single_use.contains(local).then_some(*local)
    }
}

/// One append found in a block: a chain of concatenations and the store of its
/// result, as adjacent statements.
#[derive(Debug)]
struct Append {
    /// How many statements it takes.
    len: usize,
    /// Where the new text goes.
    slot: Slot,
    /// The temporary holding the old text, unless the first concatenation reads
    /// the place itself.
    snapshot: Option<LocalId>,
    /// The texts added at the end, in order.
    pieces: Vec<Operand>,
    /// The source of the temporary the append no longer needs.
    span: Span,
}

impl Append {
    /// The append whose first concatenation is the first of `statements`.
    fn at(
        statements: &[Statement],
        body: Body<'_>,
        facts: &BodyFacts,
        slots: &TextSlots,
    ) -> Option<Self> {
        let mut pieces = Vec::new();
        let mut left: Option<&Operand> = None;
        // The concatenation the previous statement left in a temporary.
        let mut built: Option<LocalId> = None;
        let mut text_ty = None;
        for (index, statement) in statements.iter().enumerate() {
            let continues = |operand: &Operand| {
                built.is_none_or(|temp| facts.single_use_read(operand) == Some(temp))
            };
            let slot = match statement {
                Statement::Assign {
                    dest,
                    value:
                        Rvalue::Binary {
                            op: BinOp::Add,
                            lhs,
                            rhs,
                        },
                } if facts.single_use.contains(dest) && continues(lhs) => {
                    left = left.or(Some(lhs));
                    pieces.push(rhs.clone());
                    let ty = body.local_decl(*dest)?.ty;
                    if *text_ty.get_or_insert(ty) != ty {
                        return None;
                    }
                    built = Some(*dest);
                    continue;
                }
                // The last concatenation is already part of the store.
                Statement::AssignPlace {
                    place,
                    value:
                        Rvalue::Binary {
                            op: BinOp::Add,
                            lhs,
                            rhs,
                        },
                } if continues(lhs) => {
                    left = left.or(Some(lhs));
                    pieces.push(rhs.clone());
                    Slot::Place(place.clone())
                }
                Statement::AssignPlace {
                    place,
                    value: Rvalue::Use(value),
                } if built.is_some() && continues(value) => Slot::Place(place.clone()),
                Statement::Assign {
                    dest,
                    value: Rvalue::GlobalSet { global, value },
                } if built.is_some()
                    && continues(value)
                    && !facts.reads.contains_key(dest)
                    && body.is_temp(*dest) =>
                {
                    Slot::Global(*global)
                }
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => return None,
            };
            let slot_ty = slots.ty(body, &slot)?;
            if text_ty.is_some_and(|ty| ty != slot_ty) {
                return None;
            }
            let old_text = left?;
            let reads_place = matches!((&slot, old_text), (Slot::Place(place), Operand::Copy(read)) if read == place);
            let snapshot = if reads_place {
                None
            } else {
                let old = facts.single_use_read(old_text)?;
                if !slot.is_read_by(facts.snapshots.get(&old)?) {
                    return None;
                }
                Some(old)
            };
            let after_store = usize::from(snapshot.is_none());
            if !pieces
                .iter()
                .skip(after_store)
                .all(|piece| slot.leaves(piece))
            {
                return None;
            }
            // Already in the shape this pass produces.
            if snapshot.is_none() && index == 0 {
                return None;
            }
            return Some(Self {
                len: index.saturating_add(1),
                slot,
                snapshot,
                pieces,
                span: body.local_decl(built.or(snapshot)?)?.span,
            });
        }
        None
    }

    /// The statements that replace it. `unit` declares a fresh temporary of the
    /// statement-only type.
    fn into_statements(self, mut unit: impl FnMut() -> LocalId) -> Vec<Statement> {
        let restored = self
            .snapshot
            .map(|old| Operand::Move(Place::Local(old)))
            .map(|old| self.slot.store(old, &mut unit));
        let mut statements: Vec<_> = restored.into_iter().collect();
        for piece in self.pieces {
            statements.push(self.slot.append(piece, &mut unit));
        }
        statements
    }
}

/// Rewrites every append of one body; true if modified.
fn append_in_body(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    slots: &TextSlots,
) -> bool {
    let facts = BodyFacts::of(Body { locals, blocks });
    let mut changed = false;
    for block in blocks {
        let mut at = 0;
        while let Some(rest) = block.statements.get(at..)
            && !rest.is_empty()
        {
            // The facts stay true: a rewrite removes only temporaries of its own
            // chain and writes no other temporary.
            let body = Body {
                locals,
                blocks: &[],
            };
            let Some(mut append) = Append::at(rest, body, &facts, slots) else {
                at = at.saturating_add(1);
                continue;
            };
            let end = at.saturating_add(append.len);
            // Nothing ran since the old text was read: it is still there.
            if let Some(before) = at.checked_sub(1)
                && let Some(old) = append.snapshot
                && block
                    .statements
                    .get(before)
                    .and_then(Statement::defs)
                    .is_some_and(|defined| defined == old)
            {
                append.snapshot = None;
                at = before;
            }
            let (ty, span) = (slots.unit, append.span);
            let statements = append.into_statements(|| unread_temp(locals, ty, span));
            let next = at.saturating_add(statements.len());
            block.statements.splice(at..end, statements);
            at = next;
            changed = true;
        }
    }
    changed
}

/// Declares a temporary of type `ty`, written at `span`.
fn unread_temp(locals: &mut Vec<LocalDecl>, ty: TypeId, span: Span) -> LocalId {
    let id = LocalId(u32::try_from(locals.len()).unwrap_or(u32::MAX));
    locals.push(LocalDecl {
        ty,
        kind: LocalKind::Temp,
        span,
        init: LocalInit::Definite,
    });
    id
}

#[cfg(test)]
mod tests {
    //! Unit tests for [`AppendInPlace`]: each shape it rewrites, and each guard
    //! of the module docs on its own. A body is one block over the locals
    //!
    //! ```text
    //! %0: param record; %1: param piece; %2: user text; %3, %4, %5: temp
    //! ```
    //!
    //! where the record's field 1 is a string and there is one string global.

    use smelt_hir::{
        BinOp, BodyId, FileId, OriginalNameTable, Span, Symbol, SymbolInterner, Type, TypeInterner,
        Visibility,
    };

    use super::AppendInPlace;
    use crate::opt::Pass;
    use crate::{
        Constant, FuncId, HirOrigin, LocalDecl, LocalId, LocalInit, LocalKind, Mir, MirField,
        MirFunction, MirGlobal, MirGlobalInit, MirInterface, Operand, Place, Rvalue, Statement,
        Terminator, format_compact,
    };

    const RECORD: LocalId = LocalId(0);
    const PIECE: LocalId = LocalId(1);
    const TEXT: LocalId = LocalId(2);
    const FIRST: LocalId = LocalId(3);
    const SECOND: LocalId = LocalId(4);
    const THIRD: LocalId = LocalId(5);

    /// The record's string field.
    const FIELD: Place = Place::Field {
        base: RECORD,
        field: Symbol(1),
    };

    /// `copy place`.
    fn copy(place: Place) -> Operand {
        Operand::Copy(place)
    }

    /// `move %n`.
    fn moved(local: LocalId) -> Operand {
        Operand::Move(Place::Local(local))
    }

    /// `dest = value`.
    fn assign(dest: LocalId, value: Rvalue) -> Statement {
        Statement::Assign { dest, value }
    }

    /// `lhs + rhs`.
    fn plus(lhs: Operand, rhs: Operand) -> Rvalue {
        Rvalue::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
        }
    }

    /// `place = value`.
    fn store(place: Place, value: Rvalue) -> Statement {
        Statement::AssignPlace { place, value }
    }

    /// Runs the pass on a body of `statements`, after `edit`, and answers its
    /// statements as `dump-mir` prints them, or `None` when nothing changed.
    fn run(statements: Vec<Statement>, edit: impl FnOnce(&mut Mir)) -> Option<Vec<String>> {
        let mut types = TypeInterner::default();
        let text = types.intern(Type::String);
        let record = types.intern(Type::Class {
            name: Symbol(0),
            args: Vec::new(),
        });
        let span = Span::new(FileId(0), 0, 0);
        let mut mir = Mir::new(
            types,
            SymbolInterner::default(),
            OriginalNameTable::default(),
        );
        mir.interfaces.push(MirInterface {
            name: Symbol(0),
            type_params: Vec::new(),
            extends: Vec::new(),
            fields: vec![MirField {
                name: Symbol(1),
                ty: text,
                visibility: Visibility::Public,
                optional: false,
                span: smelt_hir::Span::new(smelt_hir::FileId(0), 0, 0),
            }],
            methods: Vec::new(),
            decode_facts: Vec::new(),
        });
        mir.globals.push(MirGlobal {
            name: Symbol(2),
            ty: text,
            init: MirGlobalInit::Constant(Constant::String(String::new())),
        });
        let mut function =
            MirFunction::new(FuncId(0), Symbol(3), HirOrigin::Body(BodyId(0)), text, span);
        let param = LocalKind::Param { symbol: None };
        for (ty, kind) in [
            (record, param),
            (text, param),
            (text, LocalKind::UserBinding(Symbol(4))),
            (text, LocalKind::Temp),
            (text, LocalKind::Temp),
            (text, LocalKind::Temp),
        ] {
            function.push_local(LocalDecl {
                ty,
                kind,
                span,
                init: LocalInit::Definite,
            });
        }
        function.params = vec![RECORD, PIECE];
        if let Some(entry) = function.blocks.first_mut() {
            entry.statements = statements;
            entry.terminator = Some(Terminator::Return(copy(Place::Local(TEXT))));
        }
        mir.functions.push(function);
        edit(&mut mir);
        AppendInPlace.run(&mut mir).then(|| {
            assert!(!AppendInPlace.run(&mut mir), "a second run finds more");
            format_compact(&mir)
                .lines()
                .skip_while(|line| !line.contains("bb0:"))
                .skip(1)
                .take_while(|line| !line.contains("return"))
                .map(|line| line.trim().to_owned())
                .collect()
        })
    }

    /// `%3 = copy field + piece; field = move %3`.
    fn field_append() -> Vec<Statement> {
        vec![
            assign(FIRST, plus(copy(FIELD), moved(PIECE))),
            store(FIELD, Rvalue::Use(moved(FIRST))),
        ]
    }

    #[test]
    fn a_field_append_reads_and_writes_one_place() {
        assert_eq!(
            run(field_append(), |_| {}),
            Some(vec!["%0.field1 = copy %0.field1 + move %1".to_owned()])
        );
    }

    /// `text += this.f()`: the old text goes back first, whatever `f` stored.
    #[test]
    fn a_text_read_before_its_piece_is_restored() {
        let statements = vec![
            assign(FIRST, Rvalue::Use(copy(FIELD))),
            store(
                FIELD,
                Rvalue::Use(Operand::Const(Constant::String("reset".to_owned()))),
            ),
            assign(SECOND, plus(moved(FIRST), moved(PIECE))),
            store(FIELD, Rvalue::Use(moved(SECOND))),
        ];
        assert_eq!(
            run(statements, |_| {}),
            Some(vec![
                "%3 = copy %0.field1".to_owned(),
                "%0.field1 = \"reset\"".to_owned(),
                "%0.field1 = move %3".to_owned(),
                "%0.field1 = copy %0.field1 + move %1".to_owned(),
            ])
        );
    }

    /// A piece read from the place after the old text went back would be wrong.
    #[test]
    fn a_piece_that_reads_the_place_is_not_moved_behind_a_store() {
        let restored = vec![
            assign(FIRST, Rvalue::Use(copy(FIELD))),
            assign(SECOND, plus(moved(FIRST), copy(FIELD))),
            store(FIELD, Rvalue::Use(moved(SECOND))),
        ];
        assert_eq!(run(restored, |_| {}), None);
        let chained = vec![
            assign(FIRST, plus(copy(FIELD), moved(PIECE))),
            assign(SECOND, plus(moved(FIRST), copy(FIELD))),
            store(FIELD, Rvalue::Use(moved(SECOND))),
        ];
        assert_eq!(run(chained, |_| {}), None);
        let itself = vec![
            assign(FIRST, Rvalue::Use(copy(Place::Local(TEXT)))),
            store(
                Place::Local(TEXT),
                plus(moved(FIRST), copy(Place::Local(TEXT))),
            ),
        ];
        assert_eq!(run(itself, |_| {}), None);
    }

    /// The first piece is read before anything is written.
    #[test]
    fn the_first_piece_may_read_the_place() {
        let statements = vec![
            assign(FIRST, plus(copy(FIELD), copy(FIELD))),
            store(FIELD, Rvalue::Use(moved(FIRST))),
        ];
        assert_eq!(
            run(statements, |_| {}),
            Some(vec![
                "%0.field1 = copy %0.field1 + copy %0.field1".to_owned()
            ])
        );
    }

    #[test]
    fn a_chain_appends_piece_by_piece() {
        let statements = vec![
            assign(FIRST, plus(copy(FIELD), moved(PIECE))),
            assign(
                SECOND,
                plus(
                    moved(FIRST),
                    Operand::Const(Constant::String("!".to_owned())),
                ),
            ),
            store(FIELD, Rvalue::Use(moved(SECOND))),
        ];
        assert_eq!(
            run(statements, |_| {}),
            Some(vec![
                "%0.field1 = copy %0.field1 + move %1".to_owned(),
                "%0.field1 = copy %0.field1 + \"!\"".to_owned(),
            ])
        );
    }

    #[test]
    fn a_module_variable_is_appended_inside_its_cell() {
        let append = |last: LocalId| {
            vec![
                assign(FIRST, Rvalue::GlobalGet { global: 0 }),
                assign(SECOND, plus(moved(FIRST), moved(PIECE))),
                assign(
                    last,
                    Rvalue::GlobalSet {
                        global: 0,
                        value: moved(SECOND),
                    },
                ),
            ]
        };
        assert_eq!(
            run(append(THIRD), |_| {}),
            Some(vec!["%6 = global_text_push #0, move %1".to_owned()])
        );
        // Something ran since the old text was read.
        let mut called = append(THIRD);
        called.insert(1, Statement::StorageLive(TEXT));
        assert_eq!(
            run(called, |_| {}).map(|mut lines| lines.split_off(2)),
            Some(vec![
                "%6 = global_set #0 = move %3".to_owned(),
                "%7 = global_text_push #0, move %1".to_owned(),
            ])
        );
        // The stored value is read: `return (g += piece)`.
        assert_eq!(run(append(TEXT), |_| {}), None);
    }

    /// The new text is read again, so it is a value of its own.
    #[test]
    fn a_result_read_twice_stays() {
        let mut statements = field_append();
        statements.push(assign(TEXT, Rvalue::Use(copy(Place::Local(FIRST)))));
        assert_eq!(run(statements, |_| {}), None);
    }

    /// The old text came from somewhere else.
    #[test]
    fn a_text_of_another_place_stays() {
        let statements = vec![
            assign(FIRST, plus(copy(Place::Local(TEXT)), moved(PIECE))),
            store(FIELD, Rvalue::Use(moved(FIRST))),
        ];
        assert_eq!(run(statements, |_| {}), None);
    }

    /// A chain through a setter would run it once per piece.
    #[test]
    fn a_field_behind_an_accessor_stays() {
        assert_eq!(
            run(field_append(), |mir| mir
                .accessor_fields
                .push((Symbol(9), Symbol(1)))),
            None
        );
    }

    /// An optional or erased field is no string storage.
    #[test]
    fn a_field_of_another_type_stays() {
        assert_eq!(
            run(field_append(), |mir| {
                let number = mir.types.intern(Type::Float);
                for field in mir
                    .interfaces
                    .iter_mut()
                    .flat_map(|interface| &mut interface.fields)
                {
                    field.ty = number;
                }
            }),
            None
        );
    }
}
