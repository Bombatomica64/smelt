//! Which texts a test found a local to be one of.
//!
//! ```ts
//! if (given === "fast" || given === "slow") mode = given;
//! ```
//!
//! `given` may hold any text, and `mode` still gets one of two: every run that comes to
//! the store passed one of the tests, and wrote `given` nowhere since
//! ([`crate::branch_facts`]). A `case` of a `switch` is a test too. A local that a
//! closure can write is never known.

use std::collections::{BTreeSet, HashMap, HashSet};

use smelt_hir::BinOp;
use smelt_hir::type_normalize::peel_optional;

use crate::branch_facts::{BranchFacts, Known, Test};
use crate::opt::shared_locals::SharedLocals;
use crate::{BodyOwner, Constant, LocalId, Mir, MirBody, Operand, Rvalue, Terminator};

/// For each local that tests found to be one of some texts, those.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TestedTexts<'mir>(HashMap<LocalId, BTreeSet<&'mir str>>);

impl<'mir> TestedTexts<'mir> {
    /// What the texts of `local` are known to be among.
    pub(super) fn of(&self, local: LocalId) -> Option<&BTreeSet<&'mir str>> {
        self.0.get(&local)
    }
}

impl Known for TestedTexts<'_> {
    fn forget(&mut self, local: LocalId) {
        self.0.remove(&local);
    }

    fn add(&mut self, more: &Self) {
        for (local, texts) in &more.0 {
            self.0
                .entry(*local)
                .and_modify(|own| own.retain(|text| texts.contains(text)))
                .or_insert_with(|| texts.clone());
        }
    }

    fn meet(&mut self, other: &Self) {
        self.0.retain(|local, own| {
            let Some(texts) = other.0.get(local) else {
                return false;
            };
            own.extend(texts);
            true
        });
    }
}

/// The tests of one body against a text written in the program.
pub(super) struct TextTests<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// The locals a closure can write.
    written_elsewhere: HashSet<LocalId>,
}

/// What the tests of `body` prove, `None` when it has none.
pub(super) fn tested_texts<'mir>(
    mir: &'mir Mir,
    body: MirBody<'mir>,
    shared: &SharedLocals,
) -> Option<BranchFacts<'mir, TextTests<'mir>>> {
    let tests = TextTests {
        mir,
        body,
        written_elsewhere: match body.owner {
            BodyOwner::Function(id) => shared.of_function(id.index()),
            BodyOwner::Closure(id) => shared.of_closure(id.index()),
        }
        .cloned()
        .unwrap_or_default(),
    };
    let has_test = body.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            statement.value().is_some_and(|value| {
                [true, false].iter().any(|is| tests.proves(value, *is).is_some())
            })
        }) || matches!(&block.terminator, Some(Terminator::Match { scrutinee, arms, .. })
            if arms.iter().any(|arm| tests.labelled(scrutinee, &arm.label) != TestedTexts::default()))
    });
    has_test.then(|| BranchFacts::of(body, tests))
}

impl<'mir> TextTests<'mir> {
    /// That `tested` is the text `constant`. `==` compares an object by what it is
    /// turned into, so without `strict` the local has to be typed as a text.
    fn is(
        &self,
        tested: &Operand,
        constant: &'mir Constant,
        strict: bool,
    ) -> Option<TestedTexts<'mir>> {
        let Constant::String(text) = constant else {
            return None;
        };
        let local = tested.local()?;
        let typed = || {
            let types = &self.mir.types;
            let held = peel_optional(types, self.body.local_decl(local)?.ty).0;
            types.get(held).map(smelt_hir::Type::is_text)
        };
        let known = !self.written_elsewhere.contains(&local) && (strict || typed() == Some(true));
        known.then(|| TestedTexts(HashMap::from([(local, BTreeSet::from([text.as_str()]))])))
    }
}

impl<'mir> Test<'mir> for TextTests<'mir> {
    type Known = TestedTexts<'mir>;

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only an equality says which text a value is"
    )]
    fn proves(&self, value: &'mir Rvalue, outcome: bool) -> Option<TestedTexts<'mir>> {
        let Rvalue::Binary { op, lhs, rhs } = value else {
            return None;
        };
        let (equal, strict) = match op {
            BinOp::Eq => (true, false),
            BinOp::NotEq => (false, false),
            BinOp::StrictEq | BinOp::JsStrictEq => (true, true),
            BinOp::StrictNotEq | BinOp::JsStrictNotEq => (false, true),
            _ => return None,
        };
        let (tested, Operand::Const(constant)) = (match rhs {
            Operand::Const(_) => (lhs, rhs),
            Operand::Copy(_) | Operand::Move(_) => (rhs, lhs),
        }) else {
            return None;
        };
        (outcome == equal)
            .then(|| self.is(tested, constant, strict))
            .flatten()
    }

    fn labelled(&self, scrutinee: &Operand, label: &'mir Constant) -> TestedTexts<'mir> {
        self.is(scrutinee, label, false).unwrap_or_default()
    }
}
