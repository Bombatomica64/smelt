//! Turning what the optimizer proved into checks the program makes.
//!
//! A wrong fact only shows in the output when the program happens to print what
//! depends on it. Here each fact is tested where it is used, so a program that
//! reaches the place is enough:
//!
//! * a number kept as an integer: every operation on it is done on `f64` too, and
//!   has to give the same number, `-0` included ([`Checks::integers`]);
//! * an optional read as present: it is not absent ([`Checks::present`]);
//! * a copy that was replaced by the variable it was made from: the variable still
//!   holds what the copy holds at each use ([`Checks::forwarded`]). This one runs in
//!   the program in front of the pass, which still has the copy.
//!
//! Three more need no check of their own. A list is indexed with `[]` where the index
//! is proved in range, which stops the program when it is not. Most lists and records
//! are behind a `RefCell`, which stops it when one is written during a loan. What is
//! lent without one, the Rust compiler checks.
//!
//! All of this is in the test: no build of a user has it.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use smelt_hir::{
    Absence, BinOp, NumericRoundOp, PrimitiveCastOp, Span, Type, TypeId, TypeInterner,
};
use smelt_mir::{
    AbsentSpelling, BasicBlock, BlockId, BuiltinFn, Callee, ConsoleArgs, Constant, LocalDecl,
    LocalId, LocalInit, LocalKind, Mir, MirBody, Operand, Place, ReadMut, Rvalue, Statement,
    Terminator,
    index::MirIndex,
    narrowing::AssertedOptionals,
    opt::{CopyPropagation, LetTempElision, Pass, TempCopyForwarding},
};

use crate::pipeline::{Built, Source, check, lower, optimized, optimized_up_to, printed};

/// What a program prints in front of a fact that does not hold.
pub(crate) const BROKEN: &str = "broken fact: ";

/// What a program prints where a fact does not hold: ours, and what Rust says itself of
/// an index, of a loan and of a value taken for present.
const SIGNS: [&str; 5] = [
    BROKEN,
    "index out of bounds",
    "already borrowed",
    "already mutably borrowed",
    "absent after narrowing",
];

/// How many fixtures are compiled at once.
const FIXTURES: usize = 32;

/// The optimized program with a check of what it claims.
pub(crate) fn claims_checked(mir: &Mir) -> Result<Mir, String> {
    let mut checked = optimized(mir)?;
    check_claims(&mut checked);
    Ok(checked)
}

/// The program in front of each run of a pass that reads through copies, with a check of
/// the copies that run reads through.
///
/// Only there is what the pass relied on true: an earlier pass may have dropped a write of
/// the source that nothing read.
pub(crate) fn forwarding_checked(mir: &Mir) -> Result<Vec<Mir>, String> {
    let (_, applied) = optimized_up_to(mir, usize::MAX)?;
    let passes = [
        CopyPropagation.name(),
        LetTempElision.name(),
        TempCopyForwarding.name(),
    ];
    let mut checked = Vec::new();
    for (number, _) in applied
        .iter()
        .enumerate()
        .filter(|(_, pass)| passes.contains(pass))
    {
        let (mut before, _) = optimized_up_to(mir, number)?;
        let (after, _) = optimized_up_to(mir, number.saturating_add(1))?;
        if check_forwarded(&mut before, &after) > 0 {
            checked.push(before);
        }
    }
    Ok(checked)
}

/// The `number`th of [`forwarding_checked`], and the optimized program where there are
/// fewer.
pub(crate) fn forwarding_checked_at(mir: &Mir, number: usize) -> Result<Mir, String> {
    forwarding_checked(mir)?
        .into_iter()
        .nth(number)
        .map_or_else(|| optimized(mir), Ok)
}

/// Runs the Node parity fixtures of one file with both kinds of check, `count` of them
/// from the one at `first` on, and answers an error that names each broken fact. The
/// output is the parity tests' to compare.
pub(crate) fn hold_in_fixtures(first: u64, count: u64) -> Result<(), String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../smelt-transpiler/tests/fixtures/node-parity");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .expect("the fixtures are there")
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|kind| kind == "ts"))
        .collect();
    files.sort();
    let at = |number: u64| usize::try_from(number).unwrap_or(usize::MAX);
    let chosen: Vec<PathBuf> = files.into_iter().skip(at(first)).take(at(count)).collect();
    let (mut ran, mut left_out, mut broken) = (0_usize, Vec::new(), String::new());
    for paths in chosen.chunks(FIXTURES) {
        let sources: Vec<Source> = paths
            .iter()
            .map(|path| {
                let name = path
                    .file_stem()
                    .expect("a file has a name")
                    .to_string_lossy();
                Source::new(
                    &name,
                    std::fs::read_to_string(path).expect("read a fixture"),
                )
            })
            .collect();
        let mut programs = Vec::new();
        for (number, source) in sources.iter().enumerate() {
            let (facts, _) = check(std::slice::from_ref(source));
            let made = catch_unwind(AssertUnwindSafe(|| {
                let mir = lower(source, &facts)?;
                let mut all = vec![claims_checked(&mir)?];
                all.extend(forwarding_checked(&mir)?);
                for checked in &all {
                    smelt_codegen_rust::emit_source(checked).map_err(|error| error.to_string())?;
                }
                Ok::<_, String>(all)
            }));
            match made {
                Ok(Ok(all)) => programs.extend(
                    (0_usize..)
                        .zip(all)
                        .map(|(variant, mir)| (format!("f{number}v{variant}"), mir)),
                ),
                // It imports another file, for most.
                Ok(Err(why)) => left_out.push(format!("{}: {why}", source.path)),
                Err(_) => left_out.push(format!("{}: panic", source.path)),
            }
        }
        let built = Built::new(&programs)?;
        for (name, _) in &programs {
            let number: usize = name
                .trim_start_matches('f')
                .split('v')
                .next()
                .and_then(|text| text.parse().ok())
                .unwrap_or(0);
            let path = sources
                .get(number)
                .map_or("", |source| source.path.as_str());
            if let Some(error) = built.errors(name).first() {
                left_out.push(format!("{path} ({name}): {}", error.text));
                continue;
            }
            ran = ran.saturating_add(1);
            let output = printed(&built, name);
            let facts: BTreeSet<&str> = output
                .lines()
                .filter(|line| SIGNS.iter().any(|sign| line.contains(sign)))
                .collect();
            for line in facts {
                let _ = writeln!(broken, "{path} ({name}): {line}");
            }
        }
    }
    let why = left_out.join("\n");
    eprintln!("{ran} programs ran; left out {}:\n{why}", left_out.len());
    if broken.is_empty() {
        Ok(())
    } else {
        Err(broken)
    }
}

/// A test put in front of a statement, or of the terminator.
struct Check {
    /// The block.
    block: usize,
    /// The statement it runs before; one past the last for the terminator.
    at: usize,
    /// What runs first, each into a new local of its type. An operand may name the
    /// result of an earlier step as the local `first + n`.
    steps: Vec<(Rvalue, TypeId)>,
    /// What to say when the last step is false; `None` for steps that only keep a
    /// value.
    message: Option<String>,
}

/// The types a check computes with.
#[derive(Clone, Copy)]
struct Kinds {
    /// `f64`.
    float: TypeId,
    /// `bool`.
    bool: TypeId,
    /// What printing answers.
    none: TypeId,
}

impl Kinds {
    /// Those of `types`.
    fn of(types: &mut TypeInterner) -> Self {
        Self {
            float: types.intern(Type::Float),
            bool: types.intern(Type::Bool),
            none: types.intern(Type::None(Absence::Undefined)),
        }
    }
}

/// The checks of one body.
struct Checks<'a> {
    /// The program's types.
    types: &'a TypeInterner,
    /// The types checks compute with.
    kinds: Kinds,
    /// The body.
    body: MirBody<'a>,
    /// What is found so far.
    found: Vec<Check>,
}

/// A read of a whole local.
const fn read(local: LocalId) -> Operand {
    Operand::Copy(Place::Local(local))
}

/// The comparison `left op right`.
const fn binary(op: BinOp, lhs: Operand, rhs: Operand) -> Rvalue {
    Rvalue::Binary { op, lhs, rhs }
}

/// Adds to `mir`, the program after the optimizer, a check of each number kept as an
/// integer and of each optional read as present.
pub(crate) fn check_claims(mir: &mut Mir) -> usize {
    let asserted = AssertedOptionals::compute(mir);
    let kinds = Kinds::of(&mut mir.types);
    let found = mir.bodies().map(|body| {
        let mut checks = Checks::new(mir, kinds, body);
        checks.integers();
        checks.present(|local| asserted.contains(body.owner, local));
        checks.found
    });
    let found = found.collect();
    insert(mir, kinds, found)
}

/// Adds to `program` a check of each copy that is read less in `after`, which is the
/// program one pass later.
fn check_forwarded(program: &mut Mir, after: &Mir) -> usize {
    keep_moved(program);
    let kinds = Kinds::of(&mut program.types);
    let found = program.bodies().zip(after.bodies()).map(|(body, after)| {
        let (before, after) = (body.view().read_counts(), after.view().read_counts());
        let fewer = |local: &LocalId| after.get(local) < before.get(local);
        let replaced = before.keys().copied().filter(fewer).collect();
        let mut checks = Checks::new(program, kinds, body);
        checks.forwarded(&replaced);
        checks.found
    });
    let found = found.collect();
    insert(program, kinds, found)
}

/// Makes each move of a whole local a copy, as lowering wrote it: a check reads the source
/// of a copy after what was its last use.
fn keep_moved(program: &mut Mir) {
    let keep = |operand: &mut Operand| {
        if let Operand::Move(Place::Local(local)) = operand {
            *operand = read(*local);
        }
    };
    for block in program.bodies_mut().flat_map(|body| body.blocks) {
        for statement in &mut block.statements {
            statement.reads_mut(|found| {
                if let ReadMut::Operand(operand) = found {
                    keep(operand);
                }
            });
        }
        if let Some(terminator) = &mut block.terminator {
            terminator.reads_mut(keep);
        }
    }
}

impl<'a> Checks<'a> {
    /// None yet.
    const fn new(mir: &'a Mir, kinds: Kinds, body: MirBody<'a>) -> Self {
        Self {
            types: &mir.types,
            kinds,
            body,
            found: Vec::new(),
        }
    }

    /// The type of `local`.
    fn type_of(&self, local: LocalId) -> Option<&'a Type> {
        let decl = self.body.locals.get(local.index())?;
        self.types.get(decl.ty)
    }

    /// `operand`, when it is a whole local or a constant.
    fn is_whole(operand: &Operand) -> bool {
        matches!(
            operand,
            Operand::Copy(Place::Local(_)) | Operand::Move(Place::Local(_)) | Operand::Const(_)
        )
    }

    /// The step that reads `operand` as a `number`.
    fn as_number(&self, operand: &Operand) -> (Rvalue, TypeId) {
        let value = match operand {
            Operand::Const(Constant::Int(value)) => {
                #[expect(clippy::cast_precision_loss, reason = "the constants are small")]
                let number = *value as f64;
                Rvalue::Use(Operand::Const(Constant::Float(number)))
            }
            Operand::Move(place) | Operand::Copy(place) => Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand: Operand::Copy(place.clone()),
            },
            Operand::Const(_) => Rvalue::Use(operand.clone()),
        };
        (value, self.kinds.float)
    }

    /// Does each operation on integers in `f64` as well, and compares.
    fn integers(&mut self) {
        for (block, code) in self.body.blocks.iter().enumerate() {
            for (at, statement) in code.statements.iter().enumerate() {
                let Statement::Assign {
                    dest,
                    value: Rvalue::Binary { op, lhs, rhs },
                } = statement
                else {
                    continue;
                };
                let is_sum = matches!(
                    op,
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
                );
                let is_integer = matches!(self.type_of(*dest), Some(Type::FixedInt(_)));
                if !is_sum || !is_integer || !Self::is_whole(lhs) || !Self::is_whole(rhs) {
                    continue;
                }
                let number = self.kinds.float;
                // The operands may be the destination: the sum comes first.
                let new = self.next_local(0);
                let raw = read(self.next_local(2));
                // An integer quotient is one the program rounds: never negative, so
                // `Math.floor`, `Math.trunc` and `| 0` agree on it.
                let whole = match op {
                    BinOp::Div => Rvalue::NumericRound {
                        op: NumericRoundOp::Floor,
                        operand: raw,
                    },
                    _ => Rvalue::Use(raw),
                };
                self.found.push(Check {
                    block,
                    at,
                    steps: vec![
                        self.as_number(lhs),
                        self.as_number(rhs),
                        (binary(*op, read(new), read(self.next_local(1))), number),
                        (whole, number),
                    ],
                    message: None,
                });
                let sum = self.next_local(0);
                let sum = LocalId(sum.0.saturating_sub(1));
                let one = Operand::Const(Constant::Float(1.0));
                let first = self.next_local(0).0;
                let step = |n: u32| read(LocalId(first.saturating_add(n)));
                self.found.push(Check {
                    block,
                    at: at.saturating_add(1),
                    steps: vec![
                        self.as_number(&read(*dest)),
                        (
                            binary(BinOp::JsStrictEq, step(0), read(sum)),
                            self.kinds.bool,
                        ),
                        (binary(BinOp::Div, one.clone(), step(0)), number),
                        (binary(BinOp::Div, one, read(sum)), number),
                        (binary(BinOp::JsStrictEq, step(2), step(3)), self.kinds.bool),
                        (binary(BinOp::And, step(1), step(4)), self.kinds.bool),
                    ],
                    message: Some(format!("integer %{} = {op:?}", dest.0)),
                });
            }
        }
    }

    /// Checks that each optional read at the type it has when present is present.
    fn present(&mut self, is_asserted: impl Fn(LocalId) -> bool) {
        for (block, code) in self.body.blocks.iter().enumerate() {
            for (at, statement) in code.statements.iter().enumerate() {
                let Statement::Assign {
                    dest,
                    value:
                        Rvalue::Use(
                            Operand::Copy(Place::Local(from)) | Operand::Move(Place::Local(from)),
                        ),
                } = statement
                else {
                    continue;
                };
                let held = self.body.locals.get(dest.index()).map(|decl| decl.ty);
                let Some(Type::Optional(inner, absence)) = self.type_of(*from) else {
                    continue;
                };
                if held != Some(*inner) || is_asserted(*from) {
                    continue;
                }
                let absent = match absence {
                    Absence::Undefined => Constant::Undefined,
                    _ => Constant::None,
                };
                self.found.push(Check {
                    block,
                    at,
                    steps: vec![(
                        binary(BinOp::JsStrictNotEq, read(*from), Operand::Const(absent)),
                        self.kinds.bool,
                    )],
                    message: Some(format!("present %{}", from.0)),
                });
            }
        }
    }

    /// Checks at each use of a copy in `replaced` that its source still holds the same.
    fn forwarded(&mut self, replaced: &HashSet<LocalId>) {
        let counts = self.body.view().assignment_counts();
        let copies: Vec<(LocalId, LocalId)> = self
            .body
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| match statement {
                Statement::Assign {
                    dest,
                    value: Rvalue::Use(Operand::Copy(Place::Local(from))),
                } if replaced.contains(dest) && counts.get(dest) == Some(&1) => {
                    Some((*dest, *from))
                }
                _ => None,
            })
            .filter(|(copy, from)| {
                let ty = |local: &LocalId| self.body.locals.get(local.index()).map(|decl| decl.ty);
                ty(copy) == ty(from)
                    && matches!(
                        self.type_of(*copy),
                        Some(Type::Float | Type::Bool | Type::String)
                    )
            })
            .collect();
        for (copy, from) in copies {
            for (block, code) in self.body.blocks.iter().enumerate() {
                let mut uses: Vec<usize> = Vec::new();
                for (at, statement) in code.statements.iter().enumerate() {
                    if statement.reads_local(copy) {
                        uses.push(at);
                    }
                }
                let last = code.terminator.as_ref();
                if last.is_some_and(|terminator| terminator.reads_local(copy)) {
                    uses.push(code.statements.len());
                }
                for at in uses {
                    let first = self.next_local(0).0;
                    let step = |n: u32| read(LocalId(first.saturating_add(n)));
                    let compare = |op, left, right| (binary(op, left, right), self.kinds.bool);
                    let steps = vec![
                        compare(BinOp::JsStrictEq, read(copy), read(from)),
                        // Both may be NaN.
                        compare(BinOp::JsStrictNotEq, read(copy), read(copy)),
                        compare(BinOp::Or, step(0), step(1)),
                    ];
                    self.found.push(Check {
                        block,
                        at,
                        steps,
                        message: Some(format!("copy %{} of %{}", copy.0, from.0)),
                    });
                }
            }
        }
    }

    /// The local that the step `n` after those so far is going to have.
    fn next_local(&self, n: usize) -> LocalId {
        // A check that prints has one local more, for what printing answers.
        let used = |check: &Check| {
            let printed = usize::from(check.message.is_some());
            check.steps.len().saturating_add(printed)
        };
        let before: usize = self.found.iter().map(used).sum();
        let position = self
            .body
            .locals
            .len()
            .saturating_add(before)
            .saturating_add(n);
        LocalId(u32::try_from(position).expect("few locals"))
    }
}

/// Puts the checks of each body into it, and counts them.
fn insert(mir: &mut Mir, kinds: Kinds, found: Vec<Vec<Check>>) -> usize {
    let mut count = 0_usize;
    for (body, checks) in mir.bodies_mut().zip(found) {
        let mut ready: Vec<(
            usize,
            usize,
            Vec<Statement>,
            Option<(LocalId, LocalId, String)>,
        )> = Vec::new();
        for check in checks {
            let Some(span) = body.blocks.get(check.block).map(|block| block.span) else {
                continue;
            };
            let mut code = Vec::new();
            let mut last = None;
            for (value, ty) in check.steps {
                let dest = push(body.locals, span, ty);
                code.push(Statement::Assign { dest, value });
                last = Some(dest);
            }
            let tested = check.message.map(|message| {
                count = count.saturating_add(1);
                let holds = last.expect("a check has steps");
                (holds, push(body.locals, span, kinds.none), message)
            });
            ready.push((check.block, check.at, code, tested));
        }
        // From the back, so the places of the others stay right.
        ready.reverse();
        ready.sort_by_key(|(block, at, ..)| std::cmp::Reverse((*block, *at)));
        for (block, at, code, tested) in ready {
            place(body.blocks, block, at, code, tested);
        }
    }
    mir.index = MirIndex::default();
    count
}

/// Adds a local of type `ty`.
fn push(locals: &mut Vec<LocalDecl>, span: Span, ty: TypeId) -> LocalId {
    let id = LocalId(u32::try_from(locals.len()).expect("few locals"));
    locals.push(LocalDecl {
        ty,
        kind: LocalKind::Temp,
        span,
        init: LocalInit::Definite,
    });
    id
}

/// Puts `code` before statement `at` of `block`, and a branch that prints the message
/// where the tested local is false.
fn place(
    blocks: &mut Vec<BasicBlock>,
    block: usize,
    at: usize,
    mut code: Vec<Statement>,
    tested: Option<(LocalId, LocalId, String)>,
) {
    let next = |offset: usize| {
        BlockId(u32::try_from(blocks.len().saturating_add(offset)).expect("few blocks"))
    };
    let (rest, report) = (next(0), next(1));
    let Some(split) = blocks.get_mut(block) else {
        return;
    };
    let tail = split.statements.split_off(at);
    split.statements.append(&mut code);
    let Some((holds, answer, message)) = tested else {
        split.statements.extend(tail);
        return;
    };
    let span = split.span;
    let made = |id, statements, terminator| BasicBlock {
        id,
        statements,
        terminator,
        method_walk: false,
        span,
    };
    let terminator = split.terminator.replace(Terminator::Switch {
        cond: read(holds),
        then_block: rest,
        else_block: report,
    });
    let text = Operand::Const(Constant::String(format!("{BROKEN}{message}")));
    let print = Terminator::Call {
        callee: Callee::Builtin(BuiltinFn::ConsoleLog {
            absent: AbsentSpelling::Undefined,
            stderr: false,
            args: ConsoleArgs::Printed,
        }),
        args: vec![text],
        dest: answer,
        target: rest,
        unwind: None,
    };
    blocks.push(made(rest, tail, terminator));
    blocks.push(made(report, Vec::new(), Some(print)));
}
