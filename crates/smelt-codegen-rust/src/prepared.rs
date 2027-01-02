//! A program ready for the Rust backend: settled MIR and its one final plan.
//!
//! ```text
//! &Mir --SettledProgram::of--> SettledProgram --prepare--> PreparedProgram
//!                                                             |- measure_typedness
//!                                                             |- attribute_calls
//!                                                             |- trace_erasure
//!                                                             `- emit_crate_with_modules
//! ```
//!
//! The representation plan is decided in [`SettledProgram::prepare`] and
//! nowhere else, so a report and the crate it describes cannot disagree. The
//! prepared program borrows its MIR: rewriting the MIR ends the borrow, and
//! with it every use of the plan made for it.
//!
//! ```no_run
//! # fn build(mut mir: smelt_mir::Mir) -> Result<(), smelt_codegen_rust::EmitError> {
//! let settled = smelt_codegen_rust::SettledProgram::of(&mir)?;
//! let prepared = settled.prepare()?;
//! prepared.measure_typedness()?;
//! mir.functions.clear();
//! # Ok(())
//! # }
//! ```
//!
//! The same program with the rewrite before the last use does not compile:
//!
//! ```compile_fail,E0502
//! # fn build(mut mir: smelt_mir::Mir) -> Result<(), smelt_codegen_rust::EmitError> {
//! let settled = smelt_codegen_rust::SettledProgram::of(&mir)?;
//! let prepared = settled.prepare()?;
//! mir.functions.clear();
//! prepared.measure_typedness()?;
//! # Ok(())
//! # }
//! ```

use std::borrow::Cow;
use std::cell::{LazyCell, OnceCell};
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use smelt_hir::{Symbol, Type, TypeId, TypeInterner};
use smelt_mir::constant_tables::ConstantTables;
use smelt_mir::stray_properties::{PropertyKey, StrayProperties, receiver_types};
use smelt_mir::{KeptValues, Mir};

use crate::added_properties::{self, Writers, Written};
use crate::emitter::call_attribution::{self, CallAttributions};
use crate::emitter::erasure_view::{self, ErasureView, Lowered};
use crate::emitter::plan::{ProvisionalPlan, RepresentationPlan, references};
use crate::emitter::typedness::{self, TypednessMeasurement};
use crate::foreign_dictionaries::ForeignDictionaries;
use crate::stray_storage::{PlannedViews, StrayPlan};
use crate::structural_views::StructuralViews;
use crate::untyped_names::ForeignMaps;
use crate::{
    CrateKind, EmitError, class_getter_slots, declared_values, destination_instances,
    function_arguments, implicit_generics, settle_class_getter_slots, settle_declared_values,
    settle_destination_instances, settle_function_arguments,
};

/// The [`Kept`] of a program, once someone asked.
type KeptProperties = OnceCell<Kept>;

/// A program with the plan of its kept properties, made at the first question and
/// good for as long as the program stays as it is: no one can change it in here.
pub struct PlannedMir {
    /// The program.
    mir: Mir,
    /// Its [`Kept`].
    kept: KeptProperties,
}

impl PlannedMir {
    /// The program.
    #[must_use]
    pub const fn mir(&self) -> &Mir {
        &self.mir
    }

    /// The program without its plan, to be changed.
    #[must_use]
    pub fn into_mir(mut self) -> Mir {
        forget_planned_types(&mut self.mir);
        self.mir
    }
}

impl From<Mir> for PlannedMir {
    fn from(mir: Mir) -> Self {
        Self {
            kept: OnceCell::new(),
            mir,
        }
    }
}

/// A program whose types are settled for emission.
///
/// Its implicit type parameters and argument lists (`implicit_generics`) are
/// decided, a function given to a class as a type argument is erased there
/// (`function_arguments`), its class getter slots are stored as accessors
/// (`class_getter_slots`), its generic calls' results have their
/// destination's type (`destination_instances`), a generic function read at an
/// instance has its declared value too (`declared_values`), the type that stores a record
/// read at several is in the type table (`record_storage`), a union of string literals that only its own
/// texts get into is an enum (`smelt_mir::literal_variants`), and a record seen as
/// one that stores a property's presence stores it too (`structural_views`).
pub struct SettledProgram<'mir> {
    /// The settled program.
    mir: Cow<'mir, Mir>,
    /// Which of its records are seen as others.
    planned_views: PlannedViews,
}

impl<'mir> SettledProgram<'mir> {
    /// Settle `mir`: borrowed when the transpiler already did
    /// (`settle_implicit_generics`, `settle_argument_lists`,
    /// `settle_function_arguments`, `settle_class_getter_slots`, `settle_destination_instances`,
    /// `settle_declared_values`), a settled copy otherwise, so codegen's own callers emit the same program.
    ///
    /// # Errors
    ///
    /// Propagates an [`EmitError`] from the argument-list settle pass.
    pub fn of(mir: &'mir Mir) -> Result<Self, EmitError> {
        Self::settle(mir, &OnceCell::new())
    }

    /// [`Self::of`], with the plan `program` may already have.
    ///
    /// # Errors
    ///
    /// As [`Self::of`].
    pub fn of_planned(program: &'mir PlannedMir) -> Result<Self, EmitError> {
        Self::settle(&program.mir, &program.kept)
    }

    /// [`Self::of`], where `kept` is where the [`Kept`] of `mir` goes.
    fn settle(mir: &'mir Mir, kept: &KeptProperties) -> Result<Self, EmitError> {
        let arguments = match implicit_generics::settled(mir)? {
            Cow::Borrowed(implicit) => function_arguments::settled(implicit),
            Cow::Owned(mut copy) => {
                settle_function_arguments(&mut copy);
                Cow::Owned(copy)
            }
        };
        let accessors = match arguments {
            Cow::Borrowed(implicit) => class_getter_slots::settled(implicit),
            Cow::Owned(mut copy) => {
                settle_class_getter_slots(&mut copy);
                Cow::Owned(copy)
            }
        };
        let instances = match accessors {
            Cow::Borrowed(program) => destination_instances::settled(program),
            Cow::Owned(mut copy) => {
                settle_destination_instances(&mut copy);
                Cow::Owned(copy)
            }
        };
        let declared = match instances {
            Cow::Borrowed(program) => declared_values::settled(program),
            Cow::Owned(mut copy) => {
                settle_declared_values(&mut copy);
                Cow::Owned(copy)
            }
        };
        let Kept {
            strays,
            entries,
            erased,
        } = match &declared {
            Cow::Borrowed(same) => kept.get_or_init(|| Kept::of(same)).clone(),
            Cow::Owned(changed) => Kept::of(changed),
        };
        let asked =
            crate::record_storage::settled(Self::with_kept_reads(declared, strays, entries)?);
        let complete = with_variants(Self::with_untyped_builds(asked));
        let (viewed, planned_views) = with_views(complete, &erased);
        Ok(Self {
            mir: viewed,
            planned_views,
        })
    }

    /// `settled` with each property and each entry that may hold a value its type does not have
    /// read as it is held where the use takes one ([`smelt_mir::read_kept_values`]).
    /// `kept` are those properties, and `entries` the containers of those entries.
    fn with_kept_reads(
        settled: Cow<'mir, Mir>,
        kept: Option<Rc<StrayPlan>>,
        entries: MixedContainers,
    ) -> Result<Cow<'mir, Mir>, EmitError> {
        if kept.is_none() && !entries.any() {
            return Ok(match settled {
                Cow::Owned(mut copy) => {
                    forget_planned_types(&mut copy);
                    Cow::Owned(copy)
                }
                Cow::Borrowed(program) => Cow::Borrowed(program),
            });
        }
        let throws = StrayProperties::of(&settled);
        let types = settled.types.clone();
        let mut copy = settled.into_owned();
        forget_planned_types(&mut copy);
        let properties = |object, field| {
            kept.as_ref().is_some_and(|strays| {
                object_records(&types, object).any(|record| {
                    strays.may_be_undeclared(record, field)
                        || (strays.keeps(record, field)
                            && throws.read_can_throw(object, PropertyKey::Field(field)))
                })
            })
        };
        let constants = ConstantTables::of(&copy);
        let kept_values = KeptValues {
            properties: &properties,
            entries: &|container| entries.holds(&types, container),
            constants: &constants,
        };
        smelt_mir::read_kept_values(&mut copy, kept_values).map_err(EmitError::new)?;
        Ok(Cow::Owned(copy))
    }

    /// `settled` with the records built from an object without a static type, or from
    /// a literal with a property they do not declare, among those whose copies take the properties the type does not declare, and with
    /// each property such an object may have a getter for stored as an accessor
    /// (`untyped_builds`).
    fn with_untyped_builds(settled: Cow<'mir, Mir>) -> Cow<'mir, Mir> {
        let mut keeping = crate::untyped_builds::records(&settled);
        let getters = crate::untyped_builds::getter_slots(&settled, &keeping);
        keeping.extend(smelt_mir::json_extras::records_built_as(
            &settled,
            &crate::json_extras::literal_targets(&settled),
        ));
        keeping.sort_unstable_by_key(|record| record.0);
        keeping.dedup();
        keeping.retain(|name| !crate::json_extras::keeps_extras(&settled, *name));
        if keeping.is_empty() && getters.is_empty() {
            return settled;
        }
        let mut copy = settled.into_owned();
        copy.accessor_fields.extend(getters);
        copy.json_extras_records.extend(keeping);
        copy.json_extras_records
            .sort_unstable_by_key(|record| record.0);
        Cow::Owned(copy)
    }

    /// The settled program.
    #[must_use]
    pub fn mir(&self) -> &Mir {
        &self.mir
    }

    /// Which records of the settled program are seen as others.
    pub(crate) const fn planned_views(&self) -> &PlannedViews {
        &self.planned_views
    }

    /// Decide the program's final representation plan.
    ///
    /// # Errors
    ///
    /// Propagates an [`EmitError`] from a type or a call that cannot be decided.
    pub fn prepare(&self) -> Result<PreparedProgram<'_>, EmitError> {
        self.prepare_for(CrateKind::Library)
    }

    /// [`Self::prepare`] for a crate of the given `kind`: what a library exports,
    /// code outside may call.
    ///
    /// # Errors
    ///
    /// As [`Self::prepare`].
    pub fn prepare_for(&self, kind: CrateKind) -> Result<PreparedProgram<'_>, EmitError> {
        debug_assert!(
            smelt_mir::validate(&self.mir).is_empty(),
            "settling left invalid MIR: {:?}",
            smelt_mir::validate(&self.mir)
        );
        let program = PreparedProgram::of(Cow::Borrowed(self.mir()), &self.planned_views, kind)?;
        debug_assert!(
            !self
                .planned_views
                .views
                .waits_for(&program.mir, &program.plan.erased_params(&program.mir)),
            "the plan erases a type parameter that a record was handed to a slot over"
        );
        program.plan.trace(&program.mir);
        Ok(program)
    }
}

/// `complete` with its views where the type parameters `erased` are no Rust generics, and
/// with the presence of each property that they need stored.
fn with_views<'mir>(
    complete: Cow<'mir, Mir>,
    erased: &HashSet<Symbol>,
) -> (Cow<'mir, Mir>, PlannedViews) {
    let views = StructuralViews::plan_at(&complete, erased);
    let keyed = crate::structural_views::presence_of_sources(&complete, &views);
    if keyed.is_empty() {
        let planned = PlannedViews::with(&complete, views);
        return (complete, planned);
    }
    let mut copy = complete.into_owned();
    copy.presence_fields.extend(keyed);
    copy.presence_fields
        .sort_unstable_by_key(|(record, field)| (record.0, field.0));
    // A property stored with its presence makes its class a shared one, which
    // the views of the generic records follow: they are planned again.
    let planned = PlannedViews::with(&copy, StructuralViews::plan_at(&copy, erased));
    (Cow::Owned(copy), planned)
}

/// Drops the types that a pass or a plan only asked about: `mir` names them nowhere. Once
/// the next type is interned they would count as the program's own, such as the
/// `Box<() => void>` that `function_arguments` stores as a `Box<unknown>`.
fn forget_planned_types(mir: &mut Mir) {
    if mir.types.late_count() > 0 {
        let named = mir.named_types();
        mir.types.forget_late(|ty| named.contains(&ty));
    }
}

/// `settled` with the literal unions that can be enums as that.
fn with_variants(settled: Cow<'_, Mir>) -> Cow<'_, Mir> {
    if settled.literal_texts.is_empty() {
        return settled;
    }
    let mut copy = settled.into_owned();
    forget_planned_types(&mut copy);
    smelt_mir::literal_variants::settle_literal_variants(&mut copy);
    Cow::Owned(copy)
}

/// `krate` with what only `program`, the program lowered from it, tells, so that it is
/// lowered again. `None` where it tells nothing new, which is most programs.
///
/// - A property of a record that an object without a static type may have a getter for
///   is one with a getter ([`smelt_hir::Crate::accessor_fields`]), so a read of it runs
///   code.
/// - Each question that the declared type of a property or an entry answered is put to the value
///   instead, where the program may leave one there that the type does not have
///   ([`smelt_hir::Crate::asking_values`]).
#[must_use]
pub fn with_facts_of(krate: &smelt_hir::Crate, program: &PlannedMir) -> Option<smelt_hir::Crate> {
    let getters = crate::untyped_builds::getters_of_untyped(&program.mir);
    let asking = asking_kept_properties(krate, program);
    if getters.is_empty() {
        return asking;
    }
    let mut told = asking.unwrap_or_else(|| krate.clone());
    told.accessor_fields.extend(getters);
    Some(told)
}

/// Records of a program, by name, whose type does not say what an object of them owns.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct OpenRecords {
    /// Those whose objects may own properties that the type does not declare. None where no
    /// such record is read at a computed key ([`Mir::keyed_record_reads`]).
    pub read: BTreeSet<String>,
    /// Those of [`Mir::listed_records`] whose objects may, and those whose objects own the
    /// declared properties but not as declared: in the order of the record they were made
    /// as, or with a value the type of the property does not have.
    pub listed: BTreeSet<String>,
}

/// The records of `mir` whose objects may own properties that the type does not declare:
/// built with them, from a value without a type or a literal, or given them by code
/// without its type, as `written` says.
pub(crate) fn records_with_more(mir: &Mir, written: &Written) -> HashSet<Symbol> {
    let mut open: HashSet<Symbol> = mir.json_extras_records.iter().copied().collect();
    open.extend(crate::untyped_builds::records(mir));
    open.extend(smelt_mir::json_extras::records_built_as(
        mir,
        &crate::json_extras::literal_targets(mir),
    ));
    open.extend(written.records(mir));
    open
}

/// The open records of `mir`.
///
/// An object has a property that its type does not declare
///
/// * when it was built with it, from a value without a type or a literal;
/// * when it is of a wider record, seen as this one;
/// * when code without its type adds it, or, for a list of what it owns, a write at a key
///   that may be any text (`crate::added_properties`). A key that can be an enum of names
///   of the record is none ([`with_variants`]).
///
/// What is read at such a key may be anything, although it goes on as what the declared
/// properties hold, so the records those hold are named too.
///
/// A key of such an object is no proof of which property it names, so its source is
/// lowered again with that (`smelt_frontend_ts::HirCtx::closed_records`).
#[must_use]
pub fn open_records(mir: &Mir) -> OpenRecords {
    let added = added_properties::added(mir);
    let open = records_with_more(mir, &added.untyped);
    // A list of what an object owns has the properties kept for a text key too.
    let at_text_keys = added.at_text_keys;
    // These are made of the whole program, and only for a record that nothing above names.
    let at_other_keys = LazyCell::new(|| {
        if mir.literal_texts.is_empty() {
            return at_text_keys.clone();
        }
        added_properties::added(&with_variants(Cow::Borrowed(mir))).at_text_keys
    });
    let views = LazyCell::new(|| StructuralViews::plan(mir));
    let strays = LazyCell::new(|| StrayPlan::of(mir, &views));
    let may_own_more = |known: &HashSet<Symbol>, record: Symbol| {
        known.contains(&record)
            || views.implementors(record).iter().any(|seen| {
                known.contains(seen)
                    || crate::structural_views::view_source_fields(mir, *seen)
                        .into_iter()
                        .flatten()
                        .any(|own| {
                            crate::classify::record_field_type(mir, record, own.name).is_none()
                        })
            })
    };
    let named = |record: Symbol| mir.symbols.get(record).map(str::to_owned);
    let listed = mir
        .listed_records
        .iter()
        .copied()
        .filter(|own| {
            may_own_more(&open, *own)
                || may_own_more(&at_text_keys, *own) && may_own_more(&at_other_keys, *own)
                || owns_otherwise(mir, &views, &strays, *own)
        })
        .filter_map(named)
        .collect();
    let is_open = |record: Symbol| may_own_more(&open, record);
    let mut read_records = mir
        .keyed_record_reads
        .iter()
        .flat_map(|(record, _)| object_records(&mir.types, *record));
    if !read_records.any(is_open) {
        return OpenRecords {
            listed,
            ..OpenRecords::default()
        };
    }
    let interfaces = mir.interfaces.iter().map(|shape| shape.name);
    let opened: Vec<Symbol> = interfaces
        .chain(mir.classes.iter().map(|class| class.name))
        .filter(|record| is_open(*record))
        .collect();
    let held = opened.iter().flat_map(|record| {
        let fields = crate::classify::record_fields(mir, *record);
        fields.into_iter().map(|field| field.ty)
    });
    let read = crate::untyped_records::records_within(mir, held)
        .into_iter()
        .chain(opened.iter().copied())
        .filter_map(named)
        .collect();
    OpenRecords { read, listed }
}

/// Whether some object of `record` holds the declared properties otherwise than declared
/// ([`OpenRecords::listed`]).
fn owns_otherwise(
    mir: &Mir,
    views: &StructuralViews,
    strays: &LazyCell<StrayPlan, impl FnOnce() -> StrayPlan>,
    record: Symbol,
) -> bool {
    let keys = |of: Symbol| {
        let mut fields = crate::classify::record_fields(mir, of);
        crate::classes::in_key_order(mir, &mut fields);
        fields.into_iter().map(|own| own.name).collect::<Vec<_>>()
    };
    !views.static_sides_of(mir, record).is_empty()
        || (views.implementors(record).iter()).any(|seen| keys(*seen) != keys(record))
        || strays.stores_any(record)
        || strays.leaves_any(record)
}

/// `krate` asking the properties and the entries of `program` what they hold, where that is anything new.
fn asking_kept_properties(
    krate: &smelt_hir::Crate,
    program: &PlannedMir,
) -> Option<smelt_hir::Crate> {
    if krate
        .bodies
        .iter()
        .all(|body| body.typed_answers().next().is_none())
    {
        return None;
    }
    // The program may not be settled yet. A view of a record at a function is one at
    // the erased value, and lowering names the reads it can make throw only once its
    // type says so.
    let kept = program
        .kept
        .get_or_init(|| Kept::of(&function_arguments::settled(&program.mir)));
    let strays = kept.strays.as_ref();
    if strays.is_none() && !kept.entries.any() {
        return None;
    }
    krate.asking_values(
        &|object, field| {
            strays.is_some_and(|plan| {
                object_records(&krate.types, object).any(|record| {
                    plan.may_be_undeclared(record, field) || plan.keeps(record, field)
                })
            })
        },
        &|container| {
            let held = smelt_hir::type_normalize::peel_optional(&krate.types, container).0;
            kept.entries.holds(&krate.types, held)
        },
    )
}

/// Which containers of a JavaScript program may hold an entry their type does not have,
/// written through another name of them.
#[derive(Clone)]
struct MixedContainers {
    /// Each `Map` of one of these types.
    maps: ForeignMaps,
    /// Each dictionary of one of these types.
    dictionaries: ForeignDictionaries,
}

impl MixedContainers {
    /// Those of `mir`, whose records are seen and hold what `planned` says.
    fn of(mir: &Mir, planned: &PlannedViews) -> Self {
        // Python reads such an entry where it emits the operation (`emitter::wide_operation`).
        if crate::stdlib::is_python(mir) {
            return Self {
                maps: ForeignMaps::default(),
                dictionaries: ForeignDictionaries::default(),
            };
        }
        Self {
            maps: planned.views.other_names().foreign_maps.clone(),
            dictionaries: ForeignDictionaries::of(mir, &planned.views, &planned.strays),
        }
    }

    /// Whether there are any.
    fn any(&self) -> bool {
        self.maps.any() || self.dictionaries.any()
    }

    /// Whether one of the type `container` is one of them.
    fn holds(&self, types: &TypeInterner, container: TypeId) -> bool {
        let is_typed = |value: TypeId| types.get(value) != Some(&Type::Unknown);
        match types.get(container) {
            Some(Type::JsMap(_, value)) => self.maps.holds(container) && is_typed(*value),
            Some(Type::Dict(_, value)) => self.dictionaries.holds(container) && is_typed(*value),
            _ => false,
        }
    }
}

/// What a program's records hold beside what their types say.
#[derive(Clone)]
struct Kept {
    /// The properties that may hold a value their type does not have, when there are any.
    strays: Option<Rc<StrayPlan>>,
    /// The containers whose entries may be of another type than theirs.
    entries: MixedContainers,
    /// The type parameters that are no Rust generics, where a record is handed to a slot
    /// over one: that function may write an erased value into the caller's object.
    erased: HashSet<Symbol>,
}

impl Kept {
    /// Find them in `mir`.
    ///
    /// Which type parameters are Rust generics is decided in the light of the views, and a
    /// record handed to a slot over one that is not is seen at other type arguments, which
    /// is a view (`structural_views::param_slots`). So the views are planned with none
    /// known to be erased, and again with those the decision erases while a record waits
    /// at a slot over one. That ends: each time there are more of them.
    ///
    /// The decision is asked once in each round, of the program that is emitted: with the
    /// read of a property or an entry that may hold a value of another type in place, which
    /// can erase one more. Asking it without those reads too would answer for no program there is.
    fn of(mir: &Mir) -> Self {
        let mut erased = HashSet::new();
        loop {
            let planned = PlannedViews::with(mir, StructuralViews::plan_at(mir, &erased));
            let is_waiting = planned.views.has_waiting(mir);
            let entries = MixedContainers::of(mir, &planned);
            let strays = Some(Rc::clone(&planned.strays))
                .filter(|strays| !strays.is_empty() || strays.has_undeclared());
            if is_waiting {
                let more = if strays.is_some() || entries.any() {
                    SettledProgram::with_kept_reads(
                        Cow::Borrowed(mir),
                        strays.clone(),
                        entries.clone(),
                    )
                    .and_then(|read| {
                        let views = StructuralViews::plan_at(&read, &erased);
                        let again = PlannedViews::with(&read, views);
                        erases_more(&read, &again, &mut erased)
                    })
                } else {
                    erases_more(mir, &planned, &mut erased)
                };
                // A program without a decision has no plan either, which says why.
                if more.is_ok_and(|more| more) {
                    continue;
                }
            }
            return Self {
                strays,
                entries,
                erased,
            };
        }
    }
}

/// Decides the generics of `mir`, seen as `planned`, and adds those that are none to
/// `erased`: whether a record waits at a slot over one.
fn erases_more(
    mir: &Mir,
    planned: &PlannedViews,
    erased: &mut HashSet<Symbol>,
) -> Result<bool, EmitError> {
    #[cfg(test)]
    tests::DECISIONS.with(|count| count.set(count.get() + 1));
    erased.extend(ProvisionalPlan::decide_with(mir, planned)?.erased_params());
    Ok(planned.views.waits_for(mir, erased))
}

/// The records and classes an object of type `object` is one of.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the search for added properties names records the same way"
)]
pub(crate) fn object_records(
    types: &TypeInterner,
    object: TypeId,
) -> impl Iterator<Item = Symbol> + '_ {
    receiver_types(types, object)
        .into_iter()
        .filter_map(|ty| match types.get(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        })
}

/// A settled program with the plan every consumer of it reads.
pub struct PreparedProgram<'mir> {
    /// The settled program, where the last read of a part of a variable takes it out.
    mir: Cow<'mir, Mir>,
    /// Its final plan.
    plan: RepresentationPlan,
}

impl<'mir> PreparedProgram<'mir> {
    /// Decide the plan of `mir`, a settled program with these `views`.
    fn of(
        mut mir: Cow<'mir, Mir>,
        views: &PlannedViews,
        kind: CrateKind,
    ) -> Result<Self, EmitError> {
        let found = references(&mir, &views.views, kind);
        if found.0.moves_parts() {
            found.0.give_up_parts(mir.to_mut());
        }
        let plan = RepresentationPlan::decide(&mir, views, found, kind)?;
        Ok(Self { mir, plan })
    }
}

impl PreparedProgram<'_> {
    /// The settled program.
    #[must_use]
    pub fn mir(&self) -> &Mir {
        &self.mir
    }

    /// The final plan.
    pub(crate) const fn plan(&self) -> &RepresentationPlan {
        &self.plan
    }

    /// The record types that the program marks `@columns` and whose lists stay rows, each
    /// with what prevents it.
    #[must_use]
    pub fn refused_columns(&self) -> &[crate::RefusedColumns] {
        self.plan.refused_columns()
    }

    /// Measure how much of the program reaches Rust typed; see
    /// [`crate::measure_typedness`].
    ///
    /// # Errors
    ///
    /// Propagates an [`EmitError`] from rendering a type.
    pub fn measure_typedness(&self) -> Result<TypednessMeasurement, EmitError> {
        typedness::measure(self)
    }

    /// Explain every call of the program; see [`crate::attribute_calls`].
    ///
    /// # Errors
    ///
    /// Propagates an [`EmitError`] from rendering a type.
    pub fn attribute_calls(
        &self,
        erasures: &[smelt_hir::ErasureRecord],
    ) -> Result<CallAttributions, EmitError> {
        // Asking how a call would be instantiated can intern a type the
        // program does not spell, which a later emission would then find: ask
        // it of a copy. The plan names functions by id, so it holds for both.
        call_attribution::attribute(
            &PreparedProgram {
                mir: Cow::Owned(self.mir().clone()),
                plan: self.plan.clone(),
            },
            erasures,
        )
    }

    /// Trace every erased use of the program to where its type was lost first;
    /// see [`crate::ErasureView`].
    ///
    /// # Errors
    ///
    /// Propagates an [`EmitError`] from rendering a type.
    pub fn trace_erasure(&self, lowered: &Lowered<'_>) -> Result<ErasureView, EmitError> {
        // A copy for the reason given in `attribute_calls`.
        erasure_view::trace(
            &PreparedProgram {
                mir: Cow::Owned(self.mir().clone()),
                plan: self.plan.clone(),
            },
            lowered,
        )
    }
}

#[cfg(test)]
mod tests {
    //! How often the generics of a program are decided to find its erased parameters: each
    //! decision is a plan of the whole program.

    use std::cell::Cell;

    use smelt_frontend_ts::HirCtx;
    use smelt_hir::FileId;

    use super::Kept;

    thread_local! {
        /// The decisions made on this thread.
        pub(super) static DECISIONS: Cell<usize> = const { Cell::new(0) };
    }

    /// The [`Kept`] of the program `source`, and the decisions it took.
    fn kept(source: &str) -> (Kept, usize) {
        let mut ctx = HirCtx::new();
        smelt_frontend_ts::to_hir(source, FileId(0), &mut ctx).expect("the program lowers");
        let mir = smelt_mir::compile(&ctx.krate).expect("the program compiles");
        DECISIONS.with(|count| count.set(0));
        let kept = Kept::of(&mir);
        (kept, DECISIONS.with(Cell::get))
    }

    /// A class whose methods take its own type parameter: no decision erases that one.
    const CACHE: &str = "class Cache<T> {\n\
         \x20 private held: T[] = [];\n\
         \x20 add(value: T): Cache<T> { this.held.push(value); return this; }\n\
         \x20 fresh(): Cache<T> { return new Cache<T>(); }\n\
         \x20 size(): number { return this.held.length; }\n\
         }\n\
         console.log(new Cache<number>().fresh().add(2).size());\n";

    /// A record given to a function that keeps its type parameters erased.
    const WRITTEN: &str = "interface Box<V> { value: V }\n\
         function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }\n\
         function write<T, U>(box: Box<T>, items: T[], into: U[]): void {\n\
         \x20 crosses(items[0], into); box.value = items[1];\n\
         }\n\
         const box: Box<string> = { value: 'a' };\n\
         write(box, ['x', 'y'], [1]);\n\
         console.log(box.value);\n";

    /// A record given to a function whose type parameter is a Rust generic.
    const GENERIC: &str = "interface Box<V> { value: V }\n\
         function put<T>(box: Box<T>, value: T): void { box.value = value; }\n\
         const box: Box<string> = { value: 'a' };\n\
         put(box, 'x');\n\
         console.log(box.value);\n";

    /// A property with a value that its type does not have.
    const STRAY: &str = "interface Named { name: string }\n\
         const named: Named = { name: 'n' };\n\
         const loose: any = named; loose.name = 5;\n\
         console.log(named.name);\n";

    #[test]
    fn the_type_parameter_of_a_class_is_not_waited_for() {
        let (found, decisions) = kept(CACHE);
        assert!(found.erased.is_empty());
        assert_eq!(decisions, 0);
    }

    /// The next round plans the views with what was erased, and then nothing waits.
    #[test]
    fn a_record_at_an_erased_slot_takes_one_decision() {
        let (found, decisions) = kept(WRITTEN);
        assert!(!found.erased.is_empty());
        assert_eq!(decisions, 1);
    }

    /// A program with a property that holds another value is decided with the reads of it
    /// in place, and not without them too.
    #[test]
    fn a_property_with_another_value_takes_no_more_decisions() {
        let (found, decisions) = kept(&format!("{GENERIC}{STRAY}"));
        assert!(found.strays.is_some());
        assert_eq!(decisions, 1);
    }
}
