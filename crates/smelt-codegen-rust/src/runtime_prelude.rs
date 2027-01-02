//! Writing the runtime into a generated crate.
//!
//! The runtime is real, compiled, unit-tested Rust in `smelt-runtime` (see that
//! crate's docs). This module is the emitter's half of the arrangement: it answers
//! the flags the runtime's markers name, from the program's
//! [`RuntimeDemand`](crate::runtime_demand::RuntimeDemand), and copies the rendered
//! text into the crate root in [`ORDER`]. Generated crates do not depend on
//! `smelt-runtime`: the text is inlined, so they stay self-contained and cannot
//! skew against a runtime version.
//!
//! # Failing loudly
//!
//! An order entry with no region, or a marker naming a flag this module does not
//! answer, is a build-breaking mistake rather than a silent omission:
//! [`emit_entries`] returns an [`EmitError`], and the tests in
//! `src/tests/runtime_manifest_tests.rs` walk the whole manifest, so a typo fails
//! the test suite rather than a user's build.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the parent module and the emitter shards"
)]

use smelt_mir::Mir;
use smelt_runtime::order::{CONSOLE_INSPECT, CONSOLE_QUOTE, Entry, ORDER};
use smelt_runtime::source::{RenderedPart, holds, item_enabled, render_item};

use crate::crate_builder::CRATE_HEADER;
use crate::emitter::weak_receiver::ShareCheck;
use crate::emitter::{self, EmitContext};
use crate::runtime_demand::{Need, RuntimeDemand};
use crate::rust::CodeWriter;
use crate::{EmitError, GeneratedAllocator, stdlib};

/// Writes `entries` under the program's flags, to a writer that indents nothing.
///
/// # Errors
///
/// Returns an [`EmitError`] when an entry names an item the runtime does not
/// define.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "`Entry` and `RenderedPart` are `#[non_exhaustive]` in their crate, so a catch-all is mandatory; a disabled item or blank line is skipped"
)]
pub(crate) fn emit_entries(
    writer: &mut CodeWriter,
    entries: &[Entry],
    mir: &Mir,
    context: &EmitContext,
    demand: &RuntimeDemand,
) -> Result<(), EmitError> {
    let facts = ProgramFacts::of(context);
    let flags = |name: &str| flag_for(demand, facts, name).unwrap_or(false);
    for entry in entries {
        match entry {
            Entry::Item(name) if item_enabled(name, &flags) => {
                let parts = render_item(name, &flags).map_err(|error| {
                    EmitError::new(format!("the runtime order names `{name}`: {error}"))
                })?;
                for part in parts {
                    match part {
                        RenderedPart::Text(text) => writer.line(text),
                        RenderedPart::Slot(slot) => emit_slot(writer, slot, mir, context)?,
                        _ => return Err(EmitError::new("unknown rendered runtime part")),
                    }
                }
            }
            Entry::Blank(expr) if holds(expr, &flags) => writer.blank_line(),
            _ => {}
        }
    }
    Ok(())
}

/// The items a program with `demand` prints values with, when it `prints` one that
/// `util.inspect` lays out.
pub(crate) fn inspect_entries(demand: &RuntimeDemand, prints: bool) -> &'static [Entry] {
    if prints || demand.has(Need::InspectStyles) {
        CONSOLE_INSPECT
    } else if demand.has(Need::ConsoleFormat) {
        CONSOLE_QUOTE
    } else {
        &[]
    }
}

/// The runtime each [`Need`] brings when a program needs nothing else.
///
/// The names start with the need. Each comes with no fact of a program and with every one,
/// and for a program that prints values and one that does not. `REQUIRES` is complete when
/// each compiles (`scripts/check_runtime_needs.py`).
#[must_use]
pub fn runtimes_by_need() -> Vec<(String, String)> {
    let mut runtimes = Vec::new();
    for need in Need::ALL {
        let demand = RuntimeDemand::closed_over(&[*need]);
        for (facts, known) in [(ProgramFacts::default(), ""), (ProgramFacts::ALL, "-facts")] {
            let flags = |flag: &str| flag_for(&demand, facts, flag).unwrap_or(false);
            let text = rendered_text(&flags);
            for (prints, how) in [(false, ""), (true, "-prints")] {
                let printing = rendered_entries(inspect_entries(&demand, prints), &flags);
                runtimes.push((
                    format!("{need:?}{known}{how}"),
                    [text.as_str(), &printing].concat(),
                ));
            }
        }
    }
    runtimes
}

/// Renders the runtime under `flags`, for code that reads its text.
pub(crate) fn rendered_text(flags: &dyn Fn(&str) -> bool) -> String {
    rendered_entries(ORDER, flags)
}

/// Renders `entries` under `flags`, for code that reads their text.
///
/// Slots hold program text, so they render as nothing here.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "`Entry` is `#[non_exhaustive]` in `smelt-runtime`, so a catch-all is mandatory; a disabled item or blank line is skipped"
)]
pub(crate) fn rendered_entries(entries: &[Entry], flags: &dyn Fn(&str) -> bool) -> String {
    let mut text = String::new();
    for entry in entries {
        match entry {
            Entry::Item(name) if item_enabled(name, flags) => {
                for part in render_item(name, flags).unwrap_or_default() {
                    if let RenderedPart::Text(lines) = part {
                        text.push_str(&lines);
                        text.push('\n');
                    }
                }
            }
            Entry::Blank(expr) if holds(expr, flags) => text.push('\n'),
            _ => {}
        }
    }
    text
}

/// Writes the lines of a program-dependent `slot`.
fn emit_slot(
    writer: &mut CodeWriter,
    slot: &str,
    mir: &Mir,
    context: &EmitContext,
) -> Result<(), EmitError> {
    match slot {
        "host_override_slots" => {
            use smelt_stdlib::runtime_symbols::host_override::{OVERRIDE_ENUM, SLOT_PREFIX};
            for (suffix, _name) in stdlib::host_override_slot_names(mir) {
                writer.line(format!(
                    "    static {SLOT_PREFIX}{suffix}: ::std::cell::RefCell<{OVERRIDE_ENUM}> = const {{ ::std::cell::RefCell::new({OVERRIDE_ENUM}::Native) }};",
                ));
            }
            Ok(())
        }
        "program_classes" => {
            for line in program_class_arms(mir, context)? {
                writer.line(line);
            }
            Ok(())
        }
        "class_own_names" => {
            for class in &mir.classes {
                let (own, prototype) = crate::class_proto::class_own_names(mir, class);
                let tag = crate::class_identity::class_tag(mir, class.name);
                writer.line(format!("    ({tag:?}, &{own:?}, &{prototype:?}),"));
            }
            Ok(())
        }
        "py_character_names" => {
            for (name, character) in stdlib::python_character_names(mir) {
                writer.line(format!("    ({name:?}, {character:?}),"));
            }
            Ok(())
        }
        "locale_text" => {
            let table = context.date_formats().date_table();
            writer.line(UNICODE_NOTICE);
            writer.line(format!(
                "static SMELT_LOCALE_TEXT: &str = {};",
                raw_text(&table)
            ));
            Ok(())
        }
        "zone_text" => {
            let table = context.date_formats().zone_table();
            writer.line(UNICODE_NOTICE);
            writer.line(format!(
                "static SMELT_ZONE_TEXT: &str = {};",
                raw_text(&table)
            ));
            Ok(())
        }
        "written_zones" => {
            for (name, changes) in context.date_formats().zones() {
                writer.line(format!("    ({name:?}, {changes:?}),"));
            }
            Ok(())
        }
        "class_value_builders" => {
            for line in class_value_builders(mir, context)? {
                writer.line(line);
            }
            Ok(())
        }
        _ => Err(EmitError::new(format!(
            "the runtime names an unknown slot `{slot}`"
        ))),
    }
}

/// What the licence of the Unicode data asks to stand with each copy of it.
const UNICODE_NOTICE: &str = "// From CLDR, Copyright (c) 1991-2025 Unicode, Inc., under the Unicode License V3: https://www.unicode.org/license.txt";

/// A text over several lines as a literal of Rust.
fn raw_text(text: &str) -> String {
    format!("r#\"{text}\"#")
}

/// The rows of the runtime's `SMELT_CLASS_VALUE_BUILDERS`: for each class
/// `x.constructor` may answer that has statics, its tag and a closure building
/// its class value.
fn class_value_builders(mir: &Mir, context: &EmitContext) -> Result<Vec<String>, EmitError> {
    let mut rows = Vec::new();
    for class in crate::class_observation::ObservedClasses::constructed_with_statics(mir) {
        let tag = crate::class_identity::class_tag(mir, class.name);
        let value = emitter::FunctionEmitter::class_value_text(mir, context, class.name)?;
        rows.push(format!("        ({tag:?}, || {value}),"));
    }
    Ok(rows)
}

/// The table rows of the runtime's `smelt_program_class`: one per program
/// class, its tag ([`crate::class_identity::class_tag`]) with its base class's
/// (`""` for a root) and its prototype methods' builder, when it has one
/// (`class_proto::class_prototype_methods_fn`).
///
/// The base is named only when it is itself a program class; otherwise the
/// prototype chain ends at `Object.prototype`. See
/// docs/design/class-prototypes.md.
fn program_class_arms(mir: &Mir, context: &EmitContext) -> Result<Vec<String>, EmitError> {
    let tag = |class| crate::class_identity::class_tag(mir, class);
    let mut arms = Vec::new();
    for class in &mir.classes {
        let base = class
            .base
            .filter(|base| mir.has_class(*base))
            .map_or_else(String::new, tag);
        let methods = if crate::class_proto::class_has_prototype_methods(mir, context, class)? {
            format!(
                "Some({}::{})",
                crate::classes::class_name_text(context, class)?,
                smelt_stdlib::runtime_symbols::boundary::PROTOTYPE_METHODS
            )
        } else {
            "None".to_owned()
        };
        arms.push(format!(
            "        ({:?}, {base:?}, {methods}),",
            tag(class.name)
        ));
    }
    Ok(arms)
}

/// The facts about a program, beyond its [`RuntimeDemand`], that a runtime
/// marker's flag can ask.
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about a program, each answered to one runtime flag; no state machine relates them"
)]
pub(crate) struct ProgramFacts {
    /// Some record type is emitted as a reference class.
    pub(crate) reference_classes: bool,
    /// Erased views of reference classes write through to their fields.
    pub(crate) erased_view_write_through: bool,
    /// Some body reads the dynamic `this` receiver channel.
    pub(crate) reads_this: bool,
    /// A `Set` or a `Map` holds functions.
    pub(crate) callback_containers: bool,
    /// Some record type is a live record (see `emitter::live_view`).
    pub(crate) live_records: bool,
    /// Some record type has an index signature.
    pub(crate) keyed_records: bool,
    /// Some generic class is widened (see `crate::class_widening`).
    pub(crate) widened_classes: bool,
    /// Some view answers a field that it cannot lend: of a widened class, of a
    /// property it converts, or of a record whose fields have `Cell`s.
    pub(crate) field_guards: bool,
    /// Some structural view converts a property
    /// (`crate::structural_views::StructuralViews::has_converted_fields`).
    pub(crate) converted_views: bool,
    /// Some record carries the identity of the function it was built from
    /// (`crate::function_identity`).
    pub(crate) function_tokens: bool,
    /// Some type may sit on a reference cycle (`crate::cycle_collection`).
    pub(crate) cycle_collection: bool,
    /// Erased objects may sit on a reference cycle.
    pub(crate) erased_cycles: bool,
    /// An erased object that contains itself may be converted to some record
    /// (`crate::self_holding`).
    pub(crate) self_holding_records: bool,
    /// A record may stand in for an object of another type
    /// (`crate::stray_storage::records`).
    pub(crate) stand_ins: bool,
    /// Two classes have one name (`crate::class_identity::tag_form`).
    pub(crate) shared_class_names: bool,
    /// Every function is Python's, whose `None` converts to a type without one
    /// (`docs/null-and-undefined.md`: an unchecked `null` throws).
    pub(crate) python: bool,
}

impl ProgramFacts {
    /// Every fact holds.
    const ALL: Self = Self {
        reference_classes: true,
        erased_view_write_through: true,
        reads_this: true,
        callback_containers: true,
        live_records: true,
        keyed_records: true,
        widened_classes: true,
        field_guards: true,
        converted_views: true,
        function_tokens: true,
        cycle_collection: true,
        erased_cycles: true,
        self_holding_records: true,
        stand_ins: true,
        shared_class_names: true,
        python: true,
    };

    /// The facts of the program `context` emits.
    pub(crate) fn of(context: &EmitContext) -> Self {
        // An accessor may answer a stand-in, which is not lent either.
        let stand_ins = context.strays().any_stands_in();
        let converted_views = context.structural_views().has_converted_fields()
            || context.structural_views().has_retargets()
            || stand_ins;
        let widened_classes = !context.widened_classes().is_empty();
        // A `Cell` lends no reference to what it holds (`crate::record_cell`).
        let lends_values = context
            .structural_views()
            .participants()
            .any(|record| context.cell_fields().splits(record));
        Self {
            reference_classes: context.has_reference_classes(),
            erased_view_write_through: context.erased_view_write_through(),
            reads_this: context.program_reads_this(),
            callback_containers: context.untyped_reads().callback_containers,
            live_records: context.has_live_records(),
            keyed_records: context.has_open_records(),
            widened_classes,
            field_guards: widened_classes || converted_views || lends_values,
            converted_views,
            function_tokens: context.has_function_tokens(),
            cycle_collection: context.cycle_plan().is_enabled(),
            erased_cycles: context.cycle_plan().erased_cycles(),
            self_holding_records: context.has_self_holding_records(),
            stand_ins,
            shared_class_names: context.has_shared_class_names(),
            python: context.is_python(),
        }
    }
}

/// Answers a flag named by a runtime marker, or `None` for a name nothing answers.
pub(crate) fn flag(context: &EmitContext, name: &str) -> Option<bool> {
    flag_for(context.demand(), ProgramFacts::of(context), name)
}

/// Whether an erased `Map` or `Set` is a view of the typed one, and a typed one
/// may be seen at other element types (`runtime/seen_container.rs`).
pub(crate) const fn has_live_containers(demand: &RuntimeDemand) -> bool {
    demand.has(Need::LiveContainers) && demand.has(Need::Unknown)
}

/// Whether the program has a `RegExp` that may be erased: the erased object is
/// then a view of the regex it was made from.
fn has_regexp_origins(demand: &RuntimeDemand) -> bool {
    demand.has(Need::RegexpValues) && demand.has(Need::Unknown)
}

/// Whether the program reads the text of a date: where it says so, and where an
/// erased value that may be a text becomes a `Date`.
fn has_date_text(demand: &RuntimeDemand) -> bool {
    demand.has(Need::JsString)
        && (demand.has(Need::DateText) || (demand.has(Need::Date) && demand.has(Need::Unknown)))
}

/// Answers a flag named by a runtime marker from a closed `demand` and the
/// program's other `facts`, or `None` for a name nothing answers.
pub(crate) fn flag_for(demand: &RuntimeDemand, facts: ProgramFacts, name: &str) -> Option<bool> {
    match name {
        // A generated object keeps its origin slot for several reasons.
        // An erased `RegExp` is a view of the regex it was made from.
        // A live dictionary view (`SmeltLiveDict`) links an erased object's store.
        // A Python exception kept as a thrown value remembers the exception.
        // A class value remembers the side an interface asks for.
        "reference_origins" => Some(
            facts.reference_classes
                || demand.has(Need::RecordViews)
                || demand.has(Need::HostOrigins)
                || demand.has(Need::ClassSides)
                || has_regexp_origins(demand)
                || (demand.has(Need::PyException) && demand.has(Need::Unknown))
                || ((demand.has(Need::LiveDicts) || demand.has(Need::Strays))
                    && demand.has(Need::Unknown)
                    && demand.has(Need::JsString)),
        ),
        // The error of a typed read that its value does not fit.
        "refuses_held_values" => Some(
            demand.has(Need::Strays)
                || has_live_containers(demand)
                || demand.has(Need::ClaimedRead)
                || demand.has(Need::MixedEntries)
                || (demand.has(Need::Int32Values) && demand.has(Need::Unknown)),
        ),
        // A text read as a dictionary, of erased values or of others.
        "text_entries" => {
            Some(demand.has(Need::UntypedDictionary) || demand.has(Need::UntypedEntries))
        }
        // A generic class converts the functions it stores through both.
        "typed_callable" => {
            Some(demand.has(Need::TypedCallable) || demand.has(Need::ArgumentAliases))
        }
        "erased_callable" => {
            Some(demand.has(Need::ErasedCallable) || demand.has(Need::ArgumentAliases))
        }
        // An erased text made a date is read by the same reader.
        "date_text" => Some(has_date_text(demand)),
        "date_year_text" => {
            Some(demand.has(Need::DateLocalString) || demand.has(Need::DateUtcString))
        }
        "date_fields" => Some(
            demand.has(Need::DepChrono) || demand.has(Need::Date) || demand.has(Need::DateText),
        ),
        "date_local_time" => Some(demand.has(Need::DateLocalTime) || has_date_text(demand)),
        // A format that is listed has its patterns for spans listed too.
        "locale_range_choice" => {
            Some(demand.has(Need::DateFormatRange) && demand.has(Need::DateFormatChoice))
        }
        "zone_names" => Some(demand.has(Need::LocaleZone) || demand.has(Need::ZoneShown)),
        "date_days" => Some(demand.has(Need::DateFromParts) || has_date_text(demand)),
        // Timers and `Date.now()` share one clock.
        "virtual_clock" => Some(demand.has(Need::Timers) || demand.has(Need::DateNow)),
        "crypto_any" => Some(
            demand.has(Need::CryptoRandomValues)
                || demand.has(Need::CryptoDigest)
                || demand.has(Need::CryptoKey),
        ),
        "regexp_origins" => Some(has_regexp_origins(demand)),
        // `[[Construct]]` and the `instanceof` walk share one callable lookup.
        "callable_of" => Some(
            demand.has(Need::Construct)
                || demand.has(Need::InstanceOfValue)
                || demand.has(Need::VitestMock),
        ),
        // A typed `Map`/`Set` needs a live erased view only where something
        // erases: the views live in the carrier's block, and a wholly typed
        // program must not pull the carrier in for them.
        "live_containers" => Some(has_live_containers(demand)),
        // A container's handle may answer from another store than its own.
        "wide_stores" => Some(demand.has(Need::PyWide) || has_live_containers(demand)),
        // What a view shows of a value it holds, and whether the typed form of an
        // untyped value says all it does.
        "shared_erasure" => Some(
            demand.has(Need::Unknown)
                && (demand.has(Need::ArgumentAliases) || has_live_containers(demand)),
        ),
        "fits_entries" => Some(demand.has(Need::MixedEntries) || has_live_containers(demand)),
        "json_quote" => Some(
            demand.has(Need::ConsoleFormat)
                || demand.has(Need::InspectStyles)
                || demand.has(Need::DepSerdeJson) && demand.has(Need::Unknown),
        ),
        // What a live view shows inside itself is live too, where the program
        // erases a container or adopts one as an argument of an erased call.
        "nested_containers" => Some(
            demand.has(Need::NestedContainers)
                && (demand.has(Need::SharedContainers) || demand.has(Need::ArgumentAliases))
                && demand.has(Need::Unknown),
        ),
        "class_own_names" => Some(
            demand.has(Need::OwnNames)
                && (demand.has(Need::ClassValue) || demand.has(Need::ClassPrototypeMethods)),
        ),
        // An erased object can stay the store behind a typed dictionary.
        "viewed_objects" => Some(demand.has(Need::AccessorDicts) || demand.has(Need::MixedEntries)),
        // The items of a wide tuple, one by one.
        "tuple_positions" => Some(flag_for(demand, facts, "nested_containers") == Some(true)),
        // Tables keyed by where a function, a list, a captured variable or a copied
        // object is stored.
        "address_hash" => Some(
            demand.has(Need::FunctionIdentity)
                || demand.has(Need::LinkedLists)
                || demand.has(Need::SharedCaptures)
                || demand.has(Need::CloneMemo),
        ),
        // An `Option` method that reads its payload by value clones it.
        "optional_clones" => Some(demand.has(Need::JsonTyped) || demand.has(Need::NullishTest)),
        // Likewise for a typed array's live erased view.
        "live_arrays" => Some(demand.has(Need::LiveArrays) && demand.has(Need::Unknown)),
        // A conversion whose failure is an answer.
        "caught_conversions" => Some(
            flag_for(demand, facts, "live_arrays") == Some(true)
                || has_live_containers(demand)
                || demand.has(Need::MethodReceivers),
        ),
        // A typed list linked to its `unknown[]` view (`crate::list_links`).
        "typed_list_links" => Some(
            flag_for(demand, facts, "list_links") == Some(true) || demand.has(Need::ViewedLists),
        ),
        "list_links" => Some(
            demand.has(Need::ListLinks)
                && demand.has(Need::LiveArrays)
                && demand.has(Need::Unknown),
        ),
        "write_through" => Some(facts.erased_view_write_through && facts.reference_classes),
        // Which part of a dictionary a view shows, typed or not.
        "dict_views" => Some(demand.has(Need::PyDictView) || demand.has(Need::PyValueMethods)),
        // A live record's map-shaped views read and write the record itself
        // (`emitter::live_view`, `smelt-runtime/src/runtime/live_view.rs`).
        // A typed dictionary's erased views use the same link (`SmeltLiveDict`).
        "live_views" => Some(
            (facts.live_records || demand.has(Need::Strays) || demand.has(Need::LiveDicts))
                && demand.has(Need::Unknown)
                && demand.has(Need::JsString),
        ),
        // A record reached by a key its type does not declare
        // (`emitter::keyed_record`).
        "keyed_records" => {
            Some(facts.keyed_records && flag_for(demand, facts, "live_views") == Some(true))
        }
        // A record's store may be a view: of a typed object, or of a record of
        // another value type (`smelt-runtime/src/runtime/record_view.rs`).
        "linked_stores" => Some(
            demand.has(Need::RecordViews) || flag_for(demand, facts, "live_views") == Some(true),
        ),
        // The conversions of erased objects that are still running.
        "open_records" => Some(facts.self_holding_records && demand.has(Need::Unknown)),
        "stand_ins" => Some(facts.stand_ins),
        "python" => Some(facts.python),
        "shared_class_names" => Some(facts.shared_class_names),
        "reads_this" => Some(facts.reads_this),
        "callback_containers" => Some(facts.callback_containers),
        // The forwards of a widened class's methods (`crate::class_widening`).
        "widened_views" => Some(facts.widened_classes),
        "field_guards" => Some(facts.field_guards),
        // The checked store of a structural view's converted property.
        "converted_views" => Some(facts.converted_views),
        // The token type of a record built from a function value.
        "function_tokens" => Some(facts.function_tokens),
        // The cycle collector (`crate::cycle_collection`).
        "cycle_collection" => Some(facts.cycle_collection),
        "erased_cycles" => Some(facts.cycle_collection && facts.erased_cycles),
        // A Python program's dicts keep insertion order; JavaScript's own-key
        // order moves array-index keys to the front.
        "js_key_order" => Some(!demand.has(Need::PyDictOrder)),
        // A Python program's tuples are set members and dict keys by value.
        "py_tuple_keys" => Some(demand.has(Need::PyDictOrder)),
        // A key that may be absent; a Python program always has the rule, and so
        // has one whose optional values erase.
        "optional_keys" => Some(
            demand.has(Need::OptionalKeys)
                || demand.has(Need::PyDictOrder)
                || demand.has(Need::Unknown),
        ),
        // A tuple's JSON text reads its items by borrow.
        "cloned_tuple_items" => Some(demand.has(Need::JsonTyped)),
        _ => need_of_flag(name).map(|need| demand.has(need)),
    }
}

/// The [`Need`] a marker's flag spells.
fn need_of_flag(name: &str) -> Option<Need> {
    Some(match name {
        "unknown" => Need::Unknown,
        "smelt_list" => Need::SmeltList,
        "linked_lists" => Need::LinkedLists,
        "removals" => Need::Removals,
        "record_list_links" => Need::RecordListLinks,
        "function_list_links" => Need::FunctionListLinks,
        "viewed_lists" => Need::ViewedLists,
        "function_identity" => Need::FunctionIdentity,
        "method_slots" => Need::MethodSlots,
        "js_keyed" => Need::JsKeyed,
        "object_ids" => Need::ObjectIds,
        "prim_set" => Need::PrimSet,
        "class_tags" => Need::ClassTags,
        "container_classes" => Need::ContainerClasses,
        "slots" => Need::Slots,
        "panic_route" => Need::PanicRoute,
        "panic_raise" => Need::PanicRaise,
        "absent_read" => Need::AbsentRead,
        "error_stack" => Need::ErrorStack,
        "method_check" => Need::MethodCheck,
        "argument_aliases" => Need::ArgumentAliases,
        "union_arm_excluded" => Need::UnionArmExcluded,
        "record_views" => Need::RecordViews,
        "list_length" => Need::ListLength,
        "list_walks" => Need::ListWalks,
        "columns" => Need::Columns,
        "map_views" => Need::MapViews,
        "py_list_sort" => Need::PyListSort,
        "bigint" => Need::BigInt,
        "wide_tuple" => Need::WideTuple,
        "symbol" => Need::Symbol,
        "generator" => Need::Generator,
        "iterator_result" => Need::IteratorResult,
        "timers" => Need::Timers,
        "all_settled" => Need::AllSettled,
        "date_now" => Need::DateNow,
        "function_names" => Need::FunctionNames,
        "date_timezone_offset" => Need::DateTimezoneOffset,
        "date_timezone_context" => Need::DateTimezoneContext,
        "date_format" | "locale_table" | "locale_date" => Need::DateFormat,
        "date_format_listed" => Need::DateFormatListed,
        "date_format_choice" | "locale_choice" | "locale_options" => Need::DateFormatChoice,
        "date_format_range" | "locale_range" => Need::DateFormatRange,
        "date_format_parts" => Need::DateFormatParts,
        "date_format_resolved" => Need::DateFormatResolved,
        "date_format_kept" => Need::DateFormatKept,
        "locale_calendars" => Need::LocaleCalendars,
        "locale_tag" => Need::LocaleTag,
        "locale_zone" => Need::LocaleZone,
        "zones" => Need::Zones,
        "zone_rules" => Need::ZoneRules,
        "written_zones" => Need::WrittenZones,
        "zone_shown" => Need::ZoneShown,
        "zone_asked" => Need::ZoneAsked,
        "date_zone_id" => Need::DateZoneId,
        "date_local_string" => Need::DateLocalString,
        "date_utc_string" => Need::DateUtcString,
        "object_integrity" => Need::ObjectIntegrity,
        "date" => Need::Date,
        "math_round" => Need::MathRound,
        "number_remainder" => Need::NumberRemainder,
        "math_extrema" => Need::MathExtrema,
        "parse_number" => Need::ParseNumber,
        "string_to_number" => Need::StringToNumber,
        "js_string" => Need::JsString,
        "js_null" => Need::JsNull,
        "variants" => Need::Variants,
        "absences" => Need::Absences,
        "nested_absence" => Need::NestedAbsence,
        "nullish_test" => Need::NullishTest,
        "null_test" => Need::NullTest,
        "py_repr" => Need::PyRepr,
        "int_bools" => Need::IntBools,
        "int_members" => Need::IntMembers,
        "py_hash" => Need::PyHash,
        "py_hash_value" => Need::PyHashValue,
        "py_object_eq" => Need::PyObjectEq,
        "py_object_hash" => Need::PyObjectHash,
        "py_unhashable" => Need::PyUnhashable,
        "py_unhashable_containers" => Need::PyUnhashableContainers,
        "py_list_store" => Need::PyListStore,
        "py_nested_exception" => Need::PyNestedException,
        "py_qualified_name" => Need::PyQualifiedName,
        "py_int_enum" => Need::PyIntEnum,
        "py_named_tuple" => Need::PyNamedTuple,
        "py_builtin_unequal" => Need::PyBuiltinUnequal,
        "erased_pattern_call" => Need::ErasedPatternCall,
        "held_regexp" => Need::HeldRegexp,
        "global_regexp" => Need::GlobalRegexp,
        "js_substitution" => Need::JsSubstitution,
        "shared_captures" => Need::SharedCaptures,
        "uri_encode" => Need::UriEncode,
        "uri_decode" => Need::UriDecode,
        "json_indent" => Need::JsonIndent,
        "json_stringify_value" => Need::JsonStringifyValue,
        "json_typed" => Need::JsonTyped,
        "json_parse" => Need::JsonParse,
        "locale_compare" => Need::LocaleCompare,
        "headers" => Need::Headers,
        "response" => Need::Response,
        "request" => Need::Request,
        "body" => Need::Body,
        "body_host_method" => Need::BodyHostMethod,
        "abort" => Need::Abort,
        "form_data" => Need::FormData,
        "blob" => Need::Blob,
        "listed_host" => Need::ListedHost,
        "url_search_params" => Need::UrlSearchParams,
        "url" => Need::Url,
        "error" => Need::Error,
        "url_throwing" => Need::UrlThrowing,
        "guarded_write" => Need::GuardedWrite,
        "class_sides" => Need::ClassSides,
        "side_properties" => Need::SideProperties,
        "text_encoder" => Need::TextEncoder,
        "text_decoder" => Need::TextDecoder,
        "byte_array" => Need::ByteArray,
        "element_store" => Need::ElementStore,
        "data_view" => Need::DataView,
        "data_view_access" => Need::DataViewAccess,
        "typed_array_view_checked" => Need::TypedArrayViewChecked,
        "string_repeat_checked" => Need::StringRepeatChecked,
        "number_format_checked" => Need::NumberFormatChecked,
        "string_normalize_to" => Need::StringNormalizeTo,
        "deep_eq" => Need::DeepEq,
        "crypto_random_values" => Need::CryptoRandomValues,
        "crypto_digest" => Need::CryptoDigest,
        "crypto_key" => Need::CryptoKey,
        "node_path" => Need::NodePath,
        "node_hash" => Need::NodeHash,
        "text_encoding" => Need::TextEncoding,
        "py_print" => Need::PyPrint,
        "console_line" => Need::ConsoleLine,
        "output_errors" => Need::OutputErrors,
        "stream_write" => Need::StreamWrite,
        "process_stream" => Need::ProcessStream,
        "process_env" => Need::ProcessEnv,
        "console_format" => Need::ConsoleFormat,
        "console_format_object" => Need::ConsoleFormatObject,
        "inspect_styles" => Need::InspectStyles,
        "console_object" => Need::ConsoleObject,
        "event_emitter" => Need::EventEmitter,
        "http_server" => Need::HttpServer,
        "fetch_server" => Need::FetchServer,
        "sqlite" => Need::Sqlite,
        "base64" => Need::Base64,
        "python_division" => Need::PythonDivision,
        "python_dict_read" => Need::PythonDictRead,
        "py_walk" => Need::PyWalk,
        "py_number_key" => Need::PyNumberKey,
        "slot_walk" => Need::SlotWalk,
        "python_list_read" => Need::PythonListRead,
        "python_unpack" => Need::PythonUnpack,
        "py_exception" => Need::PyException,
        "py_exception_context" => Need::PyExceptionContext,
        "py_exception_class" => Need::PyExceptionClass,
        "py_task" => Need::PyTask,
        "py_int" => Need::PyInt,
        "py_str_methods" => Need::PyStrMethods,
        "py_str_positions" => Need::PyStrPositions,
        "py_format" => Need::PyFormat,
        "py_percent" => Need::PyPercent,
        "py_sort" => Need::PySort,
        "py_collections" => Need::PyCollections,
        "py_range" => Need::PyRange,
        "py_range_object" => Need::PyRangeObject,
        "py_text" => Need::PyText,
        "py_bytes" => Need::PyBytes,
        "py_path" => Need::PyPath,
        "py_file" => Need::PyFile,
        "py_re" => Need::PyRe,
        "py_character_names" => Need::PyCharacterNames,
        "py_system" => Need::PySystem,
        "py_standard_files" => Need::PyStandardFiles,
        "py_exit" => Need::PyExit,
        "py_argparse" => Need::PyArgparse,
        "py_process" => Need::PyProcess,
        "py_shutil" => Need::PyShutil,
        "py_temporary" => Need::PyTemporary,
        "py_handle" => Need::PyHandle,
        "py_os_error" => Need::PyOsError,
        "py_call_binding" => Need::PyCallBinding,
        "py_held_call" => Need::PyHeldCall,
        "counted_calls" => Need::CountedCalls,
        "list_order" => Need::ListOrder,
        "py_tuple" => Need::PyTuple,
        "py_frozen_set" => Need::PyFrozenSet,
        "py_dict_view" => Need::PyDictView,
        "py_memo" => Need::PyMemo,
        "module_state" => Need::ModuleState,
        "py_value" => Need::PyValue,
        "py_typed_dict" => Need::PyTypedDict,
        "py_typed_params" => Need::PyTypedParams,
        "py_value_ops" => Need::PyValueOps,
        "py_value_methods" => Need::PyValueMethods,
        "py_wide" => Need::PyWide,
        "py_lru_cache" => Need::PyLruCache,
        "py_json_loads" => Need::PyJsonLoads,
        "py_json_dumps" => Need::PyJsonDumps,
        "py_json_indent" => Need::PyJsonIndent,
        "claimed_read" => Need::ClaimedRead,
        "list_check" => Need::ListCheck,
        "builtin_record" => Need::BuiltinRecord,
        "binding" => Need::Binding,
        "binding_tdz" => Need::BindingTdz,
        "binding_py" => Need::BindingPy,
        "record" => Need::Record,
        "global_object" => Need::GlobalObject,
        "unknown_assign" => Need::UnknownAssign,
        "reg_exp_compile" => Need::RegExpCompile,
        "regexp_literals" => Need::RegexpLiterals,
        "vitest_mock" => Need::VitestMock,
        "test_runner" => Need::TestRunner,
        "fast_check" => Need::FastCheck,
        "structured_clone" => Need::StructuredClone,
        "clone_memo" => Need::CloneMemo,
        "structured_clone_typed" => Need::StructuredCloneTyped,
        "promise_any" => Need::PromiseAny,
        "object_to_primitive" => Need::ObjectToPrimitive,
        "boxed_primitives" => Need::BoxedPrimitives,
        "untyped_number" => Need::UntypedNumber,
        "untyped_text" => Need::UntypedText,
        "untyped_list" => Need::UntypedList,
        "untyped_items" => Need::UntypedItems,
        "callback_list_views" => Need::CallbackListViews,
        "untyped_dictionary" => Need::UntypedDictionary,
        "untyped_entries" => Need::UntypedEntries,
        "callable_handle_read" => Need::CallableHandleRead,
        "callable_handle_of" => Need::CallableHandleOf,
        "date_from_parts" => Need::DateFromParts,
        "time_value" => Need::TimeValue,
        "prototype_members" => Need::PrototypeMembers,
        "prototype_to_json" => Need::PrototypeToJson,
        "number_locale" => Need::NumberLocale,
        "structured_clone_throws" => Need::StructuredCloneThrows,
        "typeof" => Need::Typeof,
        "concat_spread" => Need::ConcatSpread,
        "define_properties" => Need::DefineProperties,
        "property_descriptor" => Need::PropertyDescriptor,
        "reflect_get" => Need::ReflectGet,
        "reflect_set" => Need::ReflectSet,
        "set_prototype_of" => Need::SetPrototypeOf,
        "host_constructor" => Need::HostConstructor,
        "this_channel" => Need::ThisChannel,
        "this_read" => Need::ThisRead,
        "method_receivers" => Need::MethodReceivers,
        "promise_receiver" => Need::PromiseReceiver,
        "construct" => Need::Construct,
        "instance_of_value" => Need::InstanceOfValue,
        "instance_of_object" => Need::InstanceOfObject,
        "class_value" => Need::ClassValue,
        "evaluation_classes" => Need::EvaluationClasses,
        "own_methods" => Need::OwnMethods,
        "host_override" => Need::HostOverride,
        "host_origins" => Need::HostOrigins,
        "erased_function" => Need::ErasedFunction,
        "erased_list_alias" => Need::ErasedListAlias,
        "optional_unknown_read" => Need::OptionalUnknownRead,
        "null_codec" => Need::NullCodec,
        "erased_list_write_back" => Need::ErasedListWriteBack,
        "erased_flat" => Need::ErasedFlat,
        "accessors" => Need::Accessors,
        "presence" => Need::Presence,
        "json_extras" => Need::JsonExtras,
        "strays" => Need::Strays,
        "accessor_dicts" => Need::AccessorDicts,
        "shared_dictionaries" => Need::SharedDictionaries,
        "mixed_entries" => Need::MixedEntries,
        "own_names" => Need::OwnNames,
        "stored_getters" => Need::StoredGetters,
        "int32_values" => Need::Int32Values,
        "python_number_format" => Need::PythonNumberFormat,
        "number_methods" => Need::NumberMethods,
        "shortest_digits" => Need::ShortestDigits,
        "dep_tokio" => Need::DepTokio,
        "dep_genawaiter" => Need::DepGenawaiter,
        "dep_reqwest" => Need::DepReqwest,
        "dep_serde_json" => Need::DepSerdeJson,
        "dep_regex" => Need::DepRegex,
        "dep_regress" => Need::DepRegress,
        "dep_rand" => Need::DepRand,
        "dep_chrono" => Need::DepChrono,
        "dep_jiff" => Need::DepJiff,
        "dep_url" => Need::DepUrl,
        "dep_unicode_normalization" => Need::DepUnicodeNormalization,
        "dep_uuid" => Need::DepUuid,
        "dep_sha" => Need::DepSha,
        "dep_hmac" => Need::DepHmac,
        "dep_md5" => Need::DepMd5,
        "dep_indexmap" => Need::DepIndexMap,
        _ => return None,
    })
}

/// Emit the runtime prelude: every runtime type and helper the program needs,
/// up to (not including) the prelude end marker. Also answers whether the
/// crate carries the erased `SmeltUnknown` carrier.
pub(crate) fn emit_runtime_prelude(
    mir: &Mir,
    context: &EmitContext,
    allocator: GeneratedAllocator,
    demand: &RuntimeDemand,
) -> Result<(String, bool), EmitError> {
    let mut writer = CodeWriter::new();
    let needs_unknown = demand.has(Need::Unknown);
    for line in CRATE_HEADER.lines() {
        writer.line(line);
    }
    // A `#[global_allocator]` is an ordinary item, not an inner attribute, so it
    // does not have to lead the file — the module-mapped root emits the `#[path]`
    // declarations ahead of everything here, and this lands below them. See
    // `GeneratedAllocator` for why a generated program installs one at all.
    if allocator == GeneratedAllocator::Mimalloc {
        writer.line("#[global_allocator]");
        writer.line("static SMELT_GLOBAL_ALLOCATOR: ::mimalloc::MiMalloc = ::mimalloc::MiMalloc;");
        writer.blank_line();
    }
    emit_entries(&mut writer, ORDER, mir, context, demand)?;
    if !context.weak_receivers().is_empty() {
        emitter::weak_receiver::emit_prelude(
            &mut writer,
            needs_unknown,
            [
                (demand.has(Need::ErasedFunction), ShareCheck::ErasedFunction),
                (
                    context.weak_receivers().has_emitter_fields(),
                    ShareCheck::Emitter,
                ),
                (demand.has(Need::Accessors), ShareCheck::Accessor),
                (demand.has(Need::Presence), ShareCheck::Presence),
            ]
            .into_iter()
            .filter_map(|(needed, check)| needed.then_some(check)),
        );
    }
    Ok((writer.finish(), needs_unknown))
}
