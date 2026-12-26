//! Every erased use of a program, traced to where its type was lost first.
//!
//! The typedness metric ([`super::typedness`]) counts how many values, reads
//! and calls are erased; the decision records (`smelt_hir::erasure`) say why a
//! frontend erased something at a source line. Neither says how many erased
//! uses one decision is behind, and a value that is erased because the value it
//! was read from is erased has no decision of its own. This view joins them:
//!
//! - [`ErasedUse`]: one use whose emitted Rust type mentions the erased value,
//!   of one [`UseKind`]. The uses the metric counts are exactly its erased
//!   ones, and the view adds the kinds it does not count;
//! - [`Origin`]: the first point where the type was lost, with the stage that
//!   lost it, the reason and the place. Every use names exactly one, so uses
//!   grouped by origin add up to the uses, and a chain of values, callers or
//!   demoted generics behind one decision is one origin, never several.
//!
//! # How an origin is found
//!
//! [`slot::Loss`] names the erased part of a type. A part the backend decided
//! (a type parameter no Rust generic carries, a union without an enum, a class
//! nothing declares) says itself what was lost. An `unknown` does not: it is
//! followed against the data flow ([`walk`]) through assignments, captures,
//! fields, returns and arguments, until a place none of whose sources is
//! erased. The decision recorded at that place is the origin.
//!
//! A type parameter erased because a call site passes it an erased argument is
//! followed into that argument, so the callers behind it are not counted as
//! causes of their own.
//!
//! # What is not known
//!
//! A place where the type is lost with no decision recorded is an origin of
//! [`LossStage::Unexplained`], naming the operation. It is a gap of this view
//! or of the records, and is reported as one, never folded into another cause.
//!
//! # A diagnostic
//!
//! Nothing here is read by a codegen decision.

mod reach;
mod records;
mod slot;
mod uses;
mod walk;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use smelt_hir::{Crate, ErasureClass, ErasureRecord, FileId, Span};

use super::plan::PlannedContext;
use super::typedness::{KindCounts, TypednessCounts};
use crate::EmitError;
use crate::prepared::PreparedProgram;

/// What a program was lowered from, beside its MIR.
#[derive(Clone, Copy)]
#[expect(
    clippy::exhaustive_structs,
    reason = "the transpiler builds it from what it lowered"
)]
pub struct Lowered<'run> {
    /// The HIR the MIR was lowered from: the spans of its declarations.
    pub krate: &'run Crate,
    /// Every decision recorded before emission: the frontends' and the settle
    /// passes'.
    pub erasures: &'run [ErasureRecord],
    /// The text each file was lowered from.
    pub texts: &'run HashMap<FileId, String>,
}

/// What kind of use an erased type is found at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum UseKind {
    /// A local: a parameter, a binding or a temporary. Counted by the metric.
    Value,
    /// A property or element read. Counted by the metric.
    Read,
    /// A call. Counted by the metric.
    Call,
    /// A store into a field, an element or a module variable.
    Write,
    /// What a function or closure returns.
    Return,
    /// A value a closure takes from around it.
    Capture,
    /// The elements of a collection the program builds.
    Element,
    /// A union of the program.
    UnionArm,
    /// A field of a class or an interface, or a module variable.
    Slot,
    /// A typed value handed to an erased slot.
    Erases,
    /// An erased value handed to a typed slot.
    Restores,
}

impl UseKind {
    /// Whether the typedness metric counts uses of this kind.
    #[must_use]
    pub const fn is_counted(self) -> bool {
        matches!(self, Self::Value | Self::Read | Self::Call)
    }
}

/// The stage of the compiler that lost a type first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum LossStage {
    /// The source itself makes the value dynamic: a genuine boundary.
    Source,
    /// The frontend had a type and lowered `unknown`, before HIR.
    Frontend,
    /// A call that does not say what a type parameter is.
    CallSite,
    /// The gate that decides which type parameters can be Rust generics.
    LiftGate,
    /// A use in the optimized body that needs more than an opaque value.
    BodyUse,
    /// MIR itself: a pass made the erased value.
    Mir,
    /// The Rust representation has no typed spelling for the type.
    Representation,
    /// No decision is recorded where the type is lost.
    Unexplained,
}

/// The first point where a type was lost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Origin {
    /// The stage that lost it.
    pub stage: LossStage,
    /// The erasure reason's name (`smelt_hir::ErasureReason::name`), or
    /// `unexplained`.
    pub reason: String,
    /// Whether a faithful lowering would hold a dynamic value there too;
    /// `None` when that is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<ErasureClass>,
    /// What was decided, without the names of the place: origins with one
    /// stage, reason and rule are one cause.
    pub rule: String,
    /// The type, parameter or operation it is about.
    pub subject: String,
    /// The function, class or module that owns the place.
    pub owner: String,
    /// The source file, as MIR records it.
    pub file: String,
    /// Where in it.
    #[serde(skip, default = "no_span")]
    pub span: Option<Span>,
    /// Whether the decision is only the nearest one recorded around the place,
    /// not one recorded at it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approximate: bool,
}

/// The place a deserialized origin has: spans are resolved to lines before a
/// record is written.
const fn no_span() -> Option<Span> {
    None
}

/// One use whose Rust type mentions the erased value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ErasedUse {
    /// The source file the metric counts its body under.
    pub file: String,
    /// Where it is.
    #[serde(skip, default = "no_span")]
    pub span: Option<Span>,
    /// The function, closure or type it belongs to.
    pub owner: String,
    /// What it is.
    pub kind: UseKind,
    /// The name of the place, `_` for a temporary.
    pub name: String,
    /// Its type in the HIR the frontend chose, where the place is one of HIR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hir: Option<String>,
    /// Its type in the optimized MIR.
    pub mir: String,
    /// Its emitted Rust type.
    pub rust: String,
    /// The origin, by position in [`ErasureView::origins`].
    pub origin: usize,
    /// Another origin that reaches the use as well, by position: the use stays
    /// erased when only its own origin gets a type. `None` when nothing else
    /// that is known reaches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<usize>,
    /// The type the source declares for the place, as it is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<String>,
    /// The places between the use and the origin, nearest first; empty where
    /// the type was lost at the use itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub through: Vec<String>,
}

/// The signature the plan gives one emitted function, for a comparison with the
/// Rust that was emitted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PlannedSignature {
    /// The Rust name it is emitted under.
    pub name: String,
    /// The function or method it is.
    pub owner: String,
    /// The source file it is counted under.
    pub file: String,
    /// How many of its parameters are erased.
    pub parameters: usize,
    /// Whether its result is.
    pub result: bool,
}

/// Every erased use of a program and the origins behind them.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct ErasureView {
    /// The erased uses.
    pub uses: Vec<ErasedUse>,
    /// Where the types were lost, each once.
    pub origins: Vec<Origin>,
    /// Every use, erased or not, by source file and kind.
    pub totals: BTreeMap<String, BTreeMap<UseKind, KindCounts>>,
    /// The recorded decisions that no erased use comes from: a trial that was
    /// thrown away, code that is not in the program, or a value that got its
    /// type back.
    pub unreached: Vec<ErasureRecord>,
    /// What the plan says each function's emitted signature is.
    pub signatures: Vec<PlannedSignature>,
}

impl ErasureView {
    /// The counts of `file` as the typedness metric reports them.
    #[must_use]
    pub fn counted(&self, file: &str) -> TypednessCounts {
        let of = |kind| {
            self.totals
                .get(file)
                .and_then(|kinds| kinds.get(&kind))
                .copied()
                .unwrap_or_default()
        };
        TypednessCounts {
            values: of(UseKind::Value),
            reads: of(UseKind::Read),
            calls: of(UseKind::Call),
        }
    }
}

/// Trace every erased use of `program`, lowered from `lowered`.
pub(crate) fn trace(
    program: &PreparedProgram<'_>,
    lowered: &Lowered<'_>,
) -> Result<ErasureView, EmitError> {
    let context = PlannedContext::for_reading(program)?;
    let slots = slot::Slots::new(program.mir(), &context, lowered.krate)?;
    let records = records::Records::new(lowered);
    let walk = walk::Walk::new(slots, records);
    uses::Inventory::new(walk).run()
}
