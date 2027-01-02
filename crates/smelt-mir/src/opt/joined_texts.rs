//! Writes a text made of several pieces in one go.
//!
//! A template lowers to one concatenation for each of its pieces:
//!
//! ```text
//! %1 = "" + copy %name
//! %2 = move %1 + "-"
//! %3 = move %2 + copy %id
//! ```
//!
//! Each makes a text that only the next one reads, and grows the one before it. A
//! hand port writes `concat` or `format!`: it knows the pieces, so it can ask for
//! the memory once. This pass makes that one operation:
//!
//! ```text
//! %3 = text_concat copy %name, "-", copy %id
//! ```
//!
//! # When
//!
//! A piece is read later than before, where the last concatenation stood. That is
//! the same text when all of this holds:
//!
//! * The texts in between are temporaries assigned once and read once, by the next
//!   concatenation.
//! * The piece is a constant, a local, or a field that no getter answers, and its
//!   type is a primitive, or an optional one: its string form runs no code.
//! * No statement in between writes the piece, moves it (a number stays where it
//!   is), or starts it anew. For a field, and for a local that a closure writes, a statement in between must also
//!   be one that looks at such values only and runs no code.
//! * The concatenations are in one block, or in blocks that can only follow one
//!   another: `${f(a)}-${f(b)}` has a call in the middle. A call may run any code.
//!   And it ends a chain with a number, which would be held through the call: where
//!   the call is inlined, a loop in it then has one register less.
//!
//! A chain that begins with a text nothing else holds (`move %text + a + b`), or with
//! the one it is stored to (`%text = copy %text + a`), stays: it grows that text. A
//! loop or a `reduce` that builds a text this way would otherwise copy all of it each
//! time.
//!
//! Behaviour and types are unchanged.

use std::collections::{BTreeMap, HashSet};

use smelt_hir::{BinOp, Type, TypeId, TypeInterner};

use super::Pass;
use super::captured_operands::{FieldTypes, place_ty, plain_fields};
use super::shared_locals::SharedLocals;
use super::temp_copy_forwarding::writes;
use crate::program_code::{ProgramCode, Scope};
use crate::{
    BasicBlock, BlockId, Body, Constant, LocalId, LocalInit, Mir, Operand, Place, Read, Rvalue,
    Statement, Terminator,
};

/// See the module docs.
#[derive(Debug, Default)]
pub struct JoinedTexts;

impl Pass for JoinedTexts {
    fn run(&self, mir: &mut Mir) -> bool {
        let shared = SharedLocals::of(mir);
        let code = ProgramCode::of(mir);
        let fields = plain_fields(mir);
        let none = HashSet::new();
        let found: Vec<Vec<Chain>> = mir
            .bodies()
            .map(|body| {
                let facts = Facts {
                    body: body.view(),
                    entry: body.entry,
                    shared: shared.of_body(body.owner).unwrap_or(&none),
                    code: &code,
                    at: body.scope(&mir.types),
                    fields: &fields,
                };
                facts.chains()
            })
            .collect();
        let changed = found.iter().any(|chains| !chains.is_empty());
        for (body, chains) in mir.bodies_mut().zip(found) {
            rewrite(body.blocks, chains);
        }
        changed
    }
}

/// Where a statement stands: its block and its position there.
type Site = (usize, usize);

/// Concatenations that make one text.
#[derive(Debug)]
struct Chain {
    /// The pieces, in order.
    pieces: Vec<Operand>,
    /// The concatenations. The last one makes the whole text.
    sites: Vec<Site>,
    /// The local that holds the text.
    text: LocalId,
    /// Whether the last concatenation stores the text elsewhere, so that the
    /// local has to be given it first.
    is_stored: bool,
    /// Whether the first piece is a text nothing else holds, which the
    /// concatenations grow.
    grows: bool,
}

/// What the guards need to know of one body.
struct Facts<'a> {
    /// The body.
    body: Body<'a>,
    /// Its first block.
    entry: BlockId,
    /// The locals a closure can write.
    shared: &'a HashSet<LocalId>,
    /// What an operation can run without naming it.
    code: &'a ProgramCode,
    /// The types of the body.
    at: Scope<'a>,
    /// The types of the fields.
    fields: &'a FieldTypes,
}

impl Facts<'_> {
    /// Every chain worth writing in one go.
    fn chains(&self) -> Vec<Chain> {
        let next = following(self.body.blocks, self.entry);
        let continued: HashSet<usize> = next.iter().flatten().copied().collect();
        let single_use = self.body.single_use_temps();
        let mut found = Vec::new();
        for first in (0..self.body.blocks.len()).filter(|block| !continued.contains(block)) {
            let mut open: Vec<Chain> = Vec::new();
            let mut at = Some(first);
            while let Some(index) = at
                && let Some(block) = self.body.blocks.get(index)
            {
                for (position, statement) in block.statements.iter().enumerate() {
                    let made = self.extended(statement, (index, position), &mut open, &mut found);
                    close(&mut open, &mut found, |chain| {
                        self.changes(statement, &chain.pieces)
                    });
                    if let Some(chain) = made {
                        let goes_on = !chain.is_stored
                            && single_use.contains(&chain.text)
                            && !chain
                                .pieces
                                .iter()
                                .any(|piece| piece.reads_local(chain.text));
                        if goes_on { &mut open } else { &mut found }.push(chain);
                    }
                }
                if let Some(terminator) = &block.terminator {
                    close(&mut open, &mut found, |chain| {
                        self.ends(terminator, &chain.pieces)
                    });
                }
                at = next.get(index).copied().flatten();
            }
            found.append(&mut open);
        }
        found.retain_mut(|chain| {
            let is_empty =
                |piece: &Operand| matches!(piece, Operand::Const(Constant::String(text)) if text.is_empty());
            chain.pieces.retain(|piece| !is_empty(piece));
            !chain.grows && chain.sites.len() > 1 && chain.pieces.len() > 1
        });
        found
    }

    /// The chain `statement` at `site` ends, when it is a concatenation: with the
    /// pieces of the chains of `open` that it reads. Those it cannot be joined to
    /// are over.
    fn extended(
        &self,
        statement: &Statement,
        site: Site,
        open: &mut Vec<Chain>,
        found: &mut Vec<Chain>,
    ) -> Option<Chain> {
        let Some(Rvalue::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
        }) = statement.value()
        else {
            return None;
        };
        let mut taken = |operand: &Operand| {
            let at = open
                .iter()
                .position(|chain| operand.local() == Some(chain.text))?;
            Some(open.swap_remove(at))
        };
        let (left, mut right) = (taken(lhs), taken(rhs));
        let stands =
            |operand: &Operand, chain: &Option<Chain>| chain.is_some() || self.is_plain(operand);
        // The local that is given the text, and whether the statement stores it on.
        let held = match statement {
            Statement::Assign { dest, .. } if self.is_text(*dest) => Some((*dest, false)),
            Statement::AssignPlace { .. } => left
                .as_ref()
                .or(right.as_ref())
                .map(|chain| (chain.text, true)),
            Statement::Assign { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        };
        let is_text_taken =
            matches!(lhs, Operand::Move(Place::Local(local)) if self.is_text(*local));
        let grows = left.as_ref().map_or(is_text_taken, |chain| chain.grows);
        // Such a text stays, and what it grows by is a text of its own.
        if grows {
            found.extend(right.take());
        }
        let adds_to_itself = match statement {
            Statement::Assign { dest, .. } => lhs.local() == Some(*dest),
            Statement::AssignPlace { place, .. } => lhs.place() == Some(place),
            Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => false,
        };
        let (Some((text, is_stored)), false, true, true) = (
            held,
            adds_to_itself,
            stands(lhs, &left),
            stands(rhs, &right),
        ) else {
            found.extend(left.into_iter().chain(right));
            return None;
        };
        let mut whole = Chain {
            pieces: Vec::new(),
            sites: Vec::new(),
            text,
            is_stored,
            grows,
        };
        for (operand, chain) in [(lhs, left), (rhs, right)] {
            match chain {
                Some(part) => {
                    whole.pieces.extend(part.pieces);
                    whole.sites.extend(part.sites);
                }
                None => whole.pieces.push(operand.clone()),
            }
        }
        whole.sites.push(site);
        Some(whole)
    }

    /// Whether `local` is a text.
    fn is_text(&self, local: LocalId) -> bool {
        let declared = self.body.local_decl(local);
        declared.is_some_and(|decl| self.at.types.get(decl.ty).is_some_and(Type::is_text))
    }

    /// Whether `local` is a number or a boolean: what moves it leaves it as it was.
    fn is_scalar(&self, local: LocalId) -> bool {
        let declared = self.body.local_decl(local);
        declared.is_some_and(|decl| {
            matches!(
                self.at.types.get(decl.ty),
                Some(Type::Bool | Type::Int | Type::Float | Type::FixedInt(_))
            )
        })
    }

    /// Whether reading `operand` and its string form run no code.
    fn is_plain(&self, operand: &Operand) -> bool {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return !matches!(operand, Operand::Const(Constant::Symbol(_)));
        };
        let is_read = match place {
            Place::Local(local) => self
                .body
                .local_decl(*local)
                .is_some_and(|decl| matches!(decl.init, LocalInit::Definite)),
            Place::Field { .. } => !self.code.getter_may_answer(self.at, place),
            Place::Index { .. } | Place::Global { .. } => false,
        };
        is_read
            && place_ty(self.at.types, self.fields, self.body.locals, place)
                .is_some_and(|ty| is_primitive(self.at.types, ty))
    }

    /// Whether `statement` may change what one of `pieces` reads.
    fn changes(&self, statement: &Statement, pieces: &[Operand]) -> bool {
        let moves = |local: LocalId| {
            let mut found = false;
            statement.reads(|read| {
                found |= matches!(read, Read::Operand(Operand::Move(place)) if place.reads_local(local));
            });
            found
        };
        let writes_local = |local: LocalId| {
            writes(statement, local)
                || matches!(statement, Statement::StorageLive(started) if *started == local)
                || !self.is_scalar(local) && moves(local)
        };
        pieces.iter().any(|piece| match piece.place() {
            None => false,
            Some(Place::Local(local)) => {
                writes_local(*local) || self.shared.contains(local) && !self.is_inert(statement)
            }
            Some(Place::Field { base, .. }) => writes_local(*base) || !self.is_inert(statement),
            Some(Place::Index { .. } | Place::Global { .. }) => true,
        })
    }

    /// Whether `statement` only makes a local of primitives it looks at.
    fn is_inert(&self, statement: &Statement) -> bool {
        let value = match statement {
            Statement::StorageLive(_) => return true,
            Statement::Assign { value, .. }
            | Statement::AssignPlace {
                place: Place::Local(_),
                value,
            } => value,
            Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => return false,
        };
        let mut is_plain = true;
        value.reads(|operand| is_plain &= self.is_plain(operand));
        is_plain
            && value.mutated_receiver().is_none()
            && !self.code.statement_may_run(self.at, statement)
    }

    /// Whether one of `pieces` may read another value after `terminator`.
    fn ends(&self, terminator: &Terminator, pieces: &[Operand]) -> bool {
        let moves = |local: LocalId| {
            let mut found = false;
            terminator.reads(|operand| {
                found |= matches!(operand, Operand::Move(place) if place.reads_local(local));
            });
            found
        };
        let calls = !matches!(terminator, Terminator::Goto(_));
        pieces.iter().any(|piece| match piece.place() {
            None => false,
            Some(Place::Local(local)) => {
                terminator.defs() == Some(*local)
                    || !self.is_scalar(*local) && moves(*local)
                    || calls && (self.shared.contains(local) || self.is_scalar(*local))
            }
            Some(_) => calls,
        })
    }
}

/// Ends the chains of `open` that `changed` picks.
fn close(open: &mut Vec<Chain>, found: &mut Vec<Chain>, changed: impl Fn(&Chain) -> bool) {
    found.extend(open.extract_if(.., |chain| changed(chain)));
}

/// Whether the values of `ty` are primitives, or absent.
fn is_primitive(types: &TypeInterner, ty: TypeId) -> bool {
    match types.get(ty) {
        Some(Type::Optional(inner, _)) => is_primitive(types, *inner),
        found => matches!(
            found,
            Some(
                Type::Bool
                    | Type::Int
                    | Type::PyInt
                    | Type::Float
                    | Type::FixedInt(_)
                    | Type::BigInt
                    | Type::String
                    | Type::PyStr
                    | Type::Variants(_)
                    | Type::None(_)
            )
        ),
    }
}

/// For each block, the one that always runs after it and after no other.
fn following(blocks: &[BasicBlock], entry: BlockId) -> Vec<Option<usize>> {
    let mut ways = vec![0_usize; blocks.len()];
    let targets = blocks
        .iter()
        .filter_map(|block| block.terminator.as_ref())
        .flat_map(Terminator::successors);
    // The body itself starts at the entry.
    for target in targets.chain([entry]) {
        if let Some(count) = ways.get_mut(target.index()) {
            *count = count.saturating_add(1);
        }
    }
    let only_way = |block: &BasicBlock| match block.terminator.as_ref()? {
        Terminator::Goto(target) | Terminator::Call { target, .. } => {
            (ways.get(target.index()) == Some(&1)).then(|| target.index())
        }
        Terminator::Await { .. }
        | Terminator::Switch { .. }
        | Terminator::Match { .. }
        | Terminator::Return(_)
        | Terminator::Throw(_) => None,
    };
    blocks.iter().map(only_way).collect()
}

/// Puts each chain where its last concatenation stands, and removes the others.
fn rewrite(blocks: &mut [BasicBlock], chains: Vec<Chain>) {
    let mut joined: BTreeMap<Site, Option<Chain>> = BTreeMap::new();
    for mut chain in chains {
        let last = chain.sites.pop();
        joined.extend(chain.sites.drain(..).map(|site| (site, None)));
        joined.extend(last.map(|site| (site, Some(chain))));
    }
    // From the end, so that the positions before hold.
    for ((block, position), chain) in joined.into_iter().rev() {
        let Some(statements) = blocks.get_mut(block).map(|found| &mut found.statements) else {
            continue;
        };
        let replaced = statements.remove(position);
        let Some(whole) = chain else {
            continue;
        };
        if let (true, Statement::AssignPlace { place, .. }) = (whole.is_stored, replaced) {
            let stored = Rvalue::Use(Operand::Move(Place::Local(whole.text)));
            statements.insert(
                position,
                Statement::AssignPlace {
                    place,
                    value: stored,
                },
            );
        }
        statements.insert(
            position,
            Statement::Assign {
                dest: whole.text,
                value: Rvalue::TextConcat {
                    pieces: whole.pieces,
                },
            },
        );
    }
}

#[cfg(test)]
mod tests {
    //! What each program's texts are made of, and each guard of the module docs.

    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    use crate::{format_compact, lower_hir, opt};

    /// The operands of every joined text of `source`, in order, as `dump-mir`
    /// prints them, but for `copy` and `move`.
    fn joined(source: &str) -> Result<Vec<String>, String> {
        let mut ctx = HirCtx::new();
        to_hir(source, FileId(0), &mut ctx).map_err(|error| format!("{error:?}"))?;
        let mut mir = lower_hir(&ctx.krate).map_err(|errors| format!("{errors:?}"))?;
        opt::optimize(&mut mir);
        Ok(format_compact(&mir)
            .lines()
            .filter_map(|line| line.split_once("text_concat "))
            .map(|(_, pieces)| pieces.replace("copy ", "").replace("move ", ""))
            .collect())
    }

    /// Checks the joined texts of the body `body` of `f(a, b, n)`, next to `declared`.
    fn check(declared: &str, body: &str, expected: &[&str]) -> Result<(), String> {
        let found = joined(&format!(
            "{declared}\nexport function f(a: string, b: string, n: number): string {{ {body} }}\n"
        ))?;
        if found == expected {
            Ok(())
        } else {
            Err(format!(
                "{body}\n  found {found:?}\n  expected {expected:?}"
            ))
        }
    }

    #[test]
    fn a_template_is_one_operation() -> Result<(), String> {
        check("", "return `${a}-${n}:${b}`;", &[r#"%0, "-", %2, ":", %1"#])?;
        check("", "return a + (b + \"x\") + a;", &[r#"%0, %1, "x", %0"#])
    }

    /// One sum needs no text in between, and an empty piece adds nothing.
    #[test]
    fn two_pieces_stay_a_sum() -> Result<(), String> {
        check("", "return a + b;", &[])?;
        check("", "return `${a}`;", &[])
    }

    #[test]
    fn a_text_that_grows_stays() -> Result<(), String> {
        check(
            "",
            "let out = a; for (let i = 0; i < n; i++) { out = out + b + i; } return out;",
            &[],
        )?;
        check(
            "",
            "return [a, b].reduce((all, one) => all + one + \",\", a);",
            &[],
        )?;
        // The piece it grows by is joined, the text itself is not.
        check(
            "",
            "let out = a; for (let i = 0; i < n; i++) { out += `<${b}>`; } return out;",
            &[r#""<", %1, ">""#],
        )
    }

    /// A call in between leaves a variable of this body alone.
    #[test]
    fn a_call_does_not_end_a_chain_of_locals() -> Result<(), String> {
        check(
            "function g(s: string): string { return s; }",
            "return `${a}-${g(b)}-${a}`;",
            &[r#"%0, "-", %5, "-", %0"#],
        )
    }

    /// A number is not held through a call.
    #[test]
    fn a_number_is_written_before_a_call() -> Result<(), String> {
        check(
            "function g(s: string): string { return s; }",
            "return `${n}-${g(b)}-${a}`;",
            &[r#"%2, "-""#],
        )
    }

    /// What the call may write is read before it.
    #[test]
    fn a_call_ends_a_chain_with_what_it_may_write() -> Result<(), String> {
        check(
            "",
            "let held = a; const set = (to: string): string => { held = to; return to; }; \
             return `${held}-${set(b)}-${n}`;",
            &[r#"%4, "-""#],
        )?;
        check(
            "class C { text = \"\"; set(to: string): string { this.text = to; return to; } }",
            "const c = new C(); return `${c.text}-${c.set(b)}-${n}`;",
            &[r#"%3.field5, "-""#],
        )
    }

    #[test]
    fn a_getter_and_an_object_are_read_where_they_stand() -> Result<(), String> {
        check(
            "class C { get text(): string { return \"t\"; } }",
            "const c = new C(); return `${a}-${c.text}-${b}`;",
            &[r#"%0, "-", %7, "-", %1"#],
        )?;
        check(
            "class C { toString(): string { return \"t\"; } }",
            "const c = new C(); return `${a}-${c}-${b}`;",
            &[r#"%0, "-", %7, "-", %1"#],
        )
    }

    /// A text that goes to a field is made first.
    #[test]
    fn a_stored_text_is_made_before_the_store() -> Result<(), String> {
        check(
            "class C { text = \"\"; }",
            "const c = new C(); c.text = `${a}:${c.text}:${b}`; return c.text;",
            &[r#"%0, ":", %3.field5, ":", %1"#],
        )
    }

    /// A variable written in between is read before the write.
    #[test]
    fn a_write_ends_a_chain() -> Result<(), String> {
        check(
            "",
            "let x = a; return `${x}-${(x = b)}-${x}`;",
            &[r#"%3, "-""#],
        )
    }
}
