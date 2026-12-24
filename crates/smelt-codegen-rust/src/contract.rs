//! Names the generated crate and the measuring tools agree on.
//!
//! `smelt-unknown-report` classifies generated lines by these spellings, so the
//! emitter and the report read them from here and cannot drift apart.

/// Sentinel comment emitted between the fixed runtime prelude and the generated
/// program body.
///
/// Every emitted crate root contains this line exactly once. It is an inert Rust
/// comment (so it never affects compilation) and the single source of truth for
/// where the shared runtime scaffolding ends. Tooling that measures
/// `SmeltUnknown` usage reads it to attribute occurrences above it to the
/// prelude and occurrences below it to program code. Because it is exported,
/// that tooling references this constant instead of hard-coding the string, so
/// the marker and its consumers can never drift apart.
pub const PRELUDE_END_MARKER: &str = "// @smelt:prelude-end — generated program below";

/// Header line that opens every generated module file, followed by the path of
/// the source file the module lowers.
///
/// A module file holds the lowering of one source file and nothing of the
/// runtime: the prelude lives in the crate root, above
/// [`PRELUDE_END_MARKER`]. So this line is provenance: tooling that classifies
/// `SmeltUnknown` reads every line of a file that carries it as program code,
/// including program items whose names the emitter minted (a module global's
/// `smelt_global_init__x__0`), instead of guessing from item names.
pub const MODULE_SOURCE_HEADER: &str = "// source: ";

/// Name prefix of the generated erased-record-to-class conversion helpers,
/// `fn <prefix><n>(smelt_value: SmeltUnknown) -> T`.
///
/// Each helper is the inverse adapter at an erased-to-typed boundary: it
/// takes the erased value and rebuilds (or recovers) the typed class. The
/// SmeltUnknown report keys its boundary classification on this prefix, since
/// the signature is the one line of a hoisted helper naming `SmeltUnknown`.
pub const RECORD_CONVERSION_HELPER_PREFIX: &str = "__smelt_from_unknown_record_";

/// Prefix of the module-level functions that erase a value by its source type
/// (`__smelt_erase_value_<n>`), where its Rust type cannot tell which absent
/// value it holds.
pub const VALUE_ERASURE_HELPER_PREFIX: &str = "__smelt_erase_value_";

/// Name prefix of the hoisted record-to-record adapters
/// (`EmitContext::record_adapter_helpers`).
pub const RECORD_ADAPTER_HELPER_PREFIX: &str = "__smelt_adapt_record_";

/// Name of the prelude helper that reads an optional erased value at the
/// erased carrier: `Option<SmeltUnknown>` to `SmeltUnknown`, absence becoming
/// `undefined`.
///
/// It converts between two erased spellings of one JavaScript value and adds
/// no erasure: the value was a `SmeltUnknown` on both sides. The emitter used
/// to assert presence here (`.expect(..)`), which panicked on an absent value;
/// the helper's name is what lets the SmeltUnknown report classify the call
/// site as the boundary it is (same reasoning as `erased_list_alias`).
pub const OPTIONAL_UNKNOWN_OR_UNDEFINED_FN: &str = "smelt_optional_unknown_or_undefined";

/// The runtime helper that reads an erased `T | null | undefined` at the erased carrier.
///
/// The input is `Option<Option<SmeltUnknown>>`: the outer `None` is
/// `undefined`, the inner `None` is `null`, a present value is itself. The
/// sibling of [`OPTIONAL_UNKNOWN_OR_UNDEFINED_FN`] for a type that admits both
/// absences, and a boundary adapter for the same reason: both sides are the
/// erased carrier.
pub const NULLISH_UNKNOWN_OR_UNDEFINED_FN: &str = "smelt_nullish_unknown_or_undefined";

/// The spellings of a widened class's instantiation-converting items.
///
/// They convert its fields and calls between two of its instantiations
/// (`crate::class_widening`): the per-field adapters
/// (`fn smelt_erase_field_<f>`, `fn smelt_extract_field_<f>`), the view trait
/// and its impl (both declare `fn smelt_root(&self)`), and the per-instantiation
/// view test (`fn smelt_may_view()`).
///
/// They are a genuine dynamic boundary: the same object is read at type
/// arguments it was not built with (`Parser<number>` as `Parser<unknown>`),
/// and the only value both instantiations can name for a field typed by the
/// class's parameters is the erased carrier. A concrete type cannot carry
/// "this field at whichever arguments the object was built with", and a
/// scoped generic would need the object's construction arguments, which the
/// wider handle's type erased. The usage report classifies these lines as
/// boundaries.
pub const WIDENED_VIEW_MARKERS: [&str; 4] = [
    "fn smelt_erase_field_",
    "fn smelt_extract_field_",
    "fn smelt_root(&self)",
    "fn smelt_may_view()",
];

/// The Rust type of a Python value of no static type (`Any`, `object`).
///
/// It is as erased as a `SmeltUnknown`: the report counts it, and typedness
/// calls a type that spells it erased.
pub const PYTHON_VALUE_TYPE: &str = "SmeltPyValue";

/// The read of a type parameter's value at the type `isinstance` found in it.
pub const PYTHON_TESTED_READ_FN: &str = "smelt_py_tested_read";

/// The conversion that stores a typed value as a [`PYTHON_VALUE_TYPE`]. The
/// report counts each as the erased value it makes.
pub const PYTHON_VALUE_STORE_FN: &str = "SmeltPyTyped::into_py_value";

/// The checked read of a [`PYTHON_VALUE_TYPE`] at a declared type: a runtime
/// check of a value that is already dynamic, so a boundary.
pub const PYTHON_VALUE_READ_FN: &str = "smelt_py_value_read";

/// The crossing of a Python value into the erased runtime, as itself.
pub const PYTHON_VALUE_INTO_ERASED_FN: &str = "smelt_py_value_into_erased";

/// The crossing of a Python value to TypeScript, as the JavaScript value of
/// its kind.
pub const PYTHON_VALUE_INTO_JS_FN: &str = "smelt_py_value_into_js";

/// The crossing back from the erased runtime to a Python value.
pub const PYTHON_VALUE_FROM_ERASED_FN: &str = "smelt_py_value_from_erased";
