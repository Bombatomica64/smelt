//! Classification: which [`Category`] one generated line falls in, and the
//! prelude and adapter region state a line scan carries to decide that.
use smelt_stdlib::runtime_symbols::boundary;
use std::ops::Range;

use super::scope::{LineSyntax, erased_token_spans};

use super::Category;

/// How a scanned file says where its runtime prelude ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    variant_size_differences,
    reason = "a two-word value copied once per scanned file"
)]
pub(super) enum PreludeBoundary {
    /// The emitter wrote [`smelt_codegen_rust::PRELUDE_END_MARKER`] at this
    /// 0-based line: every line at or before it is prelude, every line after
    /// it is program. Authoritative; no per-line heuristic runs.
    Marker {
        /// Index of the marker line.
        line: usize,
    },
    /// A module file: it opens with
    /// [`smelt_codegen_rust::MODULE_SOURCE_HEADER`], so it is the lowering of
    /// one source file and holds no runtime prelude. Every line is program,
    /// a program item with an emitter-minted name (`smelt_global_init__x__0`)
    /// included. Authoritative; no per-line heuristic runs.
    Module,
    /// Neither marker: the coarse `smelt_*` helper tracking of
    /// [`update_prelude_helper_state`] decides line by line.
    Heuristic {
        /// Whether the scan is inside a prelude helper definition.
        in_prelude_helper: bool,
    },
}

/// Where one scanned line sits relative to the runtime prelude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LineSite {
    /// At or before the prelude marker: always runtime prelude.
    Prelude,
    /// Program text; `in_prelude_helper` is the heuristic's verdict in a
    /// marker-less file and always `false` after a marker.
    Program {
        /// Whether the heuristic places the line inside a prelude helper.
        in_prelude_helper: bool,
    },
    /// Program text by provenance: after the prelude marker, or anywhere in a
    /// module file. No name heuristic applies, so a program item whose name
    /// the emitter minted (`fn smelt_global_init__x__0`) is program code from
    /// its signature on.
    ProgramByProvenance,
}

impl PreludeBoundary {
    /// The boundary of a whole file's text.
    pub(super) fn of(text: &str) -> Self {
        if let Some(line) = text
            .lines()
            .position(|line| line.trim() == smelt_codegen_rust::PRELUDE_END_MARKER)
        {
            return Self::Marker { line };
        }
        // The header sits in the file's opening comment block, before any item.
        let names_its_source = text
            .lines()
            .take_while(|line| line.starts_with("//"))
            .any(|line| line.starts_with(smelt_codegen_rust::MODULE_SOURCE_HEADER));
        if names_its_source {
            Self::Module
        } else {
            Self::Heuristic {
                in_prelude_helper: false,
            }
        }
    }

    /// Place line `index` (whose text is `line`), advancing the heuristic.
    pub(super) fn advance(&mut self, index: usize, line: &str) -> LineSite {
        match self {
            Self::Marker { line: marker } if index <= *marker => LineSite::Prelude,
            Self::Marker { .. } | Self::Module => LineSite::ProgramByProvenance,
            Self::Heuristic { in_prelude_helper } => {
                update_prelude_helper_state(line, in_prelude_helper);
                LineSite::Program {
                    in_prelude_helper: *in_prelude_helper,
                }
            }
        }
    }
}

/// Tracks whether the scan is inside a generated boundary adapter.
///
/// An adapter converts one program type to or from the erased form, so its body
/// is the sanctioned typed-to-erased crossing itself: `SmeltUnknown` there is
/// the adapter's purpose, not a value that lost its type. Classifying by the
/// enclosing item keeps the rule narrow: erasure in a program field, signature
/// or method still reads as avoidable, even beside an adapter in the same
/// `impl`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct AdapterBody {
    /// The exact line that closes the open adapter, while inside one.
    closing: Option<&'static str>,
}

impl AdapterBody {
    /// Whether `line` belongs to an adapter, advancing past it.
    pub(super) fn advance(&mut self, line: &str) -> bool {
        if let Some(closing) = self.closing {
            if line == closing {
                self.closing = None;
            }
            return true;
        }
        let Some(closing) = adapter_item_closing(line) else {
            return false;
        };
        if opens_more_braces_than_it_closes(line) {
            self.closing = Some(closing);
        }
        true
    }
}

/// The line closing the adapter that `line` opens, if it opens one.
///
/// Trait impls are matched by the trait they implement: a generic bound such
/// as `impl<T: IntoSmeltUnknown> Default for Cell<T>` names the trait too, and
/// is not an adapter. `from_smelt_unknown` is matched as a method because its
/// `impl` block also holds the program's own methods.
///
/// `SmeltLiveObject` is the same crossing as `IntoSmeltUnknown`, one property
/// at a time: a live record's erased view reads and writes the record through
/// it (`smelt-codegen-rust/src/emitter/live_view.rs`), so the field erasures
/// that were the body of the record's `IntoSmeltUnknown` impl are its body
/// instead. The record's own fields and every typed use of it stay outside the
/// impl and stay judged (`live_object_impl_is_an_adapter` in the tests).
fn adapter_item_closing(line: &str) -> Option<&'static str> {
    let implements_adapter = line.starts_with("impl")
        && (line.contains(" IntoSmeltUnknown for ")
            || line.contains(" SmeltFromUnknown for ")
            || line.contains(" SmeltPyTyped for ")
            || line.contains(" SmeltLiveObject for "));
    if implements_adapter
        || line.starts_with("fn __smelt_from_unknown_record_")
        || line.starts_with("fn smelt_decode_")
    {
        return Some("}");
    }
    // The erasure of a class of a polymorphic hierarchy
    // (`codegen::class_polymorphism`): a polymorphic handle's
    // `IntoSmeltUnknown` dispatches to the concrete instance, whose erasure
    // body therefore lives in an inherent method beside the class's own
    // methods (`__smelt_own_into_smelt_unknown`, and the generated field
    // projection `__smelt_project_into_smelt_unknown` it may fall back to).
    // Each is an `IntoSmeltUnknown` body moved, not program code.
    (line.starts_with("    fn from_smelt_unknown(")
        || line.starts_with("    fn __smelt_own_into_smelt_unknown(")
        || line.starts_with("    fn __smelt_project_into_smelt_unknown("))
    .then_some("    }")
}

/// Update whether we are inside a `smelt_*` runtime prelude helper definition.
///
/// The prelude helpers are emitted as free functions named `smelt_...` (or `fn
/// smelt_...`), and the `SmeltUnknown` enum/impls are prelude too. Because Rust
/// item bodies are brace-balanced we cannot cheaply track nesting line-by-line
/// without a real parser, so this uses a coarse, documented heuristic: a helper
/// definition line *starts* a prelude region, and a line that is exactly a
/// closing brace at column zero *ends* it. This is sufficient because generated
/// helpers are top-level items whose closing brace sits at the left margin.
pub(super) fn update_prelude_helper_state(line: &str, in_prelude_helper: &mut bool) {
    let trimmed = line.trim_start();
    if is_prelude_definition_start(trimmed) {
        *in_prelude_helper = true;
        // A one-line helper (`fn smelt_x(...) -> ... { ... }`) both opens and
        // closes on the same line; treat a line that ends with `}` as closed.
        if line.trim_end().ends_with('}') && !opens_more_braces_than_it_closes(line) {
            *in_prelude_helper = false;
        }
        return;
    }
    if *in_prelude_helper && line == "}" {
        *in_prelude_helper = false;
    }
}

/// Whether a trimmed line begins a runtime-prelude item definition.
fn is_prelude_definition_start(trimmed: &str) -> bool {
    trimmed.starts_with("fn smelt_")
        || trimmed.starts_with("pub fn smelt_")
        || trimmed.starts_with("async fn smelt_")
        || trimmed.starts_with("pub async fn smelt_")
        || trimmed.starts_with("pub enum SmeltUnknown")
        || trimmed.starts_with("enum SmeltUnknown")
        || trimmed.starts_with("impl SmeltUnknown")
        || trimmed.starts_with("impl Clone for SmeltUnknown")
        || trimmed.starts_with("impl PartialEq for SmeltUnknown")
        || trimmed.starts_with("impl Default for SmeltUnknown")
        || trimmed.starts_with("impl ::std::fmt::Debug for SmeltUnknown")
}

/// Whether a line opens more braces than it closes (i.e. leaves a block open).
fn opens_more_braces_than_it_closes(line: &str) -> bool {
    let opens = line.matches('{').count();
    let closes = line.matches('}').count();
    opens > closes
}

/// Classify each counted erased token of one line, in order.
///
/// # Heuristics (documented, ordered)
///
/// The order matters: the first matching rule wins.
///
/// 1. **Runtime prelude** — the line defines the `SmeltUnknown` enum/impls or
///    sits inside a `smelt_*` helper body (`in_prelude_helper`). This is the
///    fixed scaffolding shared by every generated crate; every token on it is
///    prelude.
/// 2. **Legitimate boundary** — the token lies in the ELEMENT a boundary
///    marker governs (`scope::LineSyntax::element_of`: the comma- or
///    semicolon-separated item of the innermost bracket group holding the
///    marker). The markers name genuine dynamic edges:
///    - `SmeltUnknown::Function` / `SmeltUnknown::Promise` — erased callables and
///      promises are irreducibly dynamic (JS closures/interop, async values).
///    - `IntoSmeltUnknown` / `into_smelt_unknown` / `to_smelt_unknown` — explicit
///      boundary adapters, exactly the sanctioned way to cross into erasure.
///    - `smelt_alias_erased_generic_list` / `smelt_alias_erased_generic_array` —
///      the identity adapters between two erased spellings of one generic array.
///    - runtime narrowing helpers (`js_typeof`, `smelt_typeof(`, `tag_check`,
///      `smelt_unknown_is_`) — inspecting an
///      already-dynamic value.
/// 3. **Avoidable erasure** — every other token. This deliberately captures
///    `SmeltUnknown` in program function signatures, `Vec<SmeltUnknown>` storage,
///    and concrete-tag construction (`SmeltUnknown::Number/String/Bool/...`) used
///    as ordinary data flow, because those are the cases concrete types, unions,
///    or generics are expected to remove. Ambiguous tokens fall here on purpose:
///    over-reporting avoidable erasure is safe for a gate.
///
/// Until 2026-12 rule 2 covered the whole LINE, so a marker on one value
/// made every other token beside it legitimate (method change in
/// `blocker-logs/smelt-unknown-report.md`). A token legitimate now was
/// legitimate then; the converse no longer holds.
pub(super) fn classify_occurrences(line: &str, in_prelude_helper: bool) -> Vec<Category> {
    if in_prelude_helper || is_prelude_definition_start(line.trim_start()) {
        return vec![Category::RuntimePrelude; erased_token_spans(line).len()];
    }
    classify_program_occurrences(line)
}

/// Classify the tokens of a line known to be program code by where it sits
/// (see [`LineSite::ProgramByProvenance`]): each boundary or avoidable, never
/// prelude.
pub(super) fn classify_program_occurrences(line: &str) -> Vec<Category> {
    let tokens = erased_token_spans(line);
    if tokens.is_empty() {
        return Vec::new();
    }
    let markers = boundary_marker_spans(line);
    if markers.is_empty() {
        return vec![Category::AvoidableErasure; tokens.len()];
    }
    let syntax = LineSyntax::of(line);
    let elements = governed_spans(line, &syntax, markers);
    tokens
        .iter()
        .map(|token| {
            if is_tag_pattern(line, token) {
                return Category::LegitimateBoundary;
            }
            let governed = elements
                .iter()
                .any(|element| element.start <= token.start && token.end <= element.end);
            if governed {
                Category::LegitimateBoundary
            } else {
                Category::AvoidableErasure
            }
        })
        .collect()
}

/// Spellings that put a line at a genuine dynamic boundary; each entry says why.
const BOUNDARY_MARKERS: [&str; 72] = [
    boundary::FUNCTION_TAG,
    // The erased callable built as its dedicated carrier struct
    // (`SmeltErasedFunction { callback: .. }`), which the report counts
    // since 2026-11 (`count_value_erasures`). It is the struct spelling of
    // `SmeltUnknown::Function` above: a closure handed to a slot whose
    // callable type is erased (`any`, `(...args: unknown[]) => unknown`), so
    // the construction is the adapter into the erased-function ABI and the
    // slot's own erasure is counted where it is declared (`let f:
    // SmeltErasedFunction;`, a struct field), which stays avoidable. Proven
    // in `erased_function_construction_is_a_boundary`.
    boundary::ERASED_FUNCTION_LITERAL,
    boundary::PROMISE_TAG,
    // A JavaScript SYMBOL value. `Symbol()` mints a value whose whole
    // meaning is a unique runtime identity with no static counterpart:
    // there is no struct, no generated union arm and no scoped generic that
    // can carry "a fresh identity, distinct from every other", because the
    // distinctness is a run-time property of the evaluation, not of a type.
    // The symbol's use as a member KEY is a different thing and is static --
    // a module-level `const K = Symbol()` folds to a synthetic member name
    // and the read resolves to that member, with no erasure at all (see
    // `computed_key_symbols::unique_symbol_key`). What stays erased is only
    // the symbol as a first-class VALUE. Proven in
    // `symbol_value_is_a_boundary` below.
    boundary::SYMBOL_TAG,
    // Recovering a symbol VALUE from the property key it indexed:
    // `Object.getOwnPropertySymbols` and erased-Map enumeration hand a
    // stored key back to the program AS A SYMBOL through the emitted
    // prelude helper `smelt_own_symbol_key_value`, the inverse whose call
    // sites appear in program code. `Reflect.ownKeys` uses the wider prelude
    // helper `smelt_key_symbol_value` instead, which also maps well-known keys
    // and is called only inside the prelude. The value it produces is a
    // `SmeltUnknown::Symbol` -- the marker directly above -- for exactly the
    // reason given there: a fresh runtime identity has no static carrier.
    // The tag sits INSIDE the helper, so the call site needs its own marker.
    // Proven in `symbol_key_inverse_is_a_boundary` below.
    boundary::OWN_SYMBOL_KEY_VALUE,
    // Aliasing an erased generic array into another erased slot
    // (`crates/smelt-codegen-rust/src/erased_list_alias.rs`). A `T[]` whose
    // `T` is out of scope is rendered under the erased-generic ABI as
    // `SmeltList<SmeltUnknown>`, since no Rust generic in scope can name
    // `T`. The emitter calls these two prelude helpers only where both sides
    // render that way and the SOURCE element is such an erased `T`: the
    // value is leaving the erased-generic ABI. The erasure happened before
    // the helper; the helper is the identity adapter between two erased
    // spellings of one JavaScript array, sharing its buffer and id.
    //
    // Deliberately narrow: a source `unknown[]` (into `unknown`, or into an
    // erased `T[]` slot) keeps a plain spelling and its avoidable
    // classification. The general list conversion
    // `Into::<SmeltList<_>>::into(` is NOT a marker either: any
    // list-typed rvalue not known to be a `SmeltList` already goes through it,
    // including ones that erase a concrete value. A
    // concrete element list or an in-scope generic `SmeltList<T>` never
    // reaches these helpers (their signatures pin `SmeltUnknown` elements, so
    // the generated crate would not compile).
    // Proven in `erased_generic_list_alias_is_a_boundary` below and in
    // `crates/smelt-codegen-rust/src/tests/the `emit_*_tests.rs` files`
    // (`erased_generic_list_into_unknown_list_takes_the_alias_helper`,
    // `erased_generic_list_argument_judges_each_side_at_its_own_scope`,
    // `concrete_list_erasure_still_converts_elements`,
    // `source_unknown_list_erasure_keeps_its_direct_wrap`).
    smelt_codegen_rust::ERASED_GENERIC_LIST_ALIAS_FN,
    smelt_codegen_rust::ERASED_GENERIC_ARRAY_ALIAS_FN,
    // Reading an optional erased value at the erased carrier
    // (`Option<SmeltUnknown>` to `SmeltUnknown`, absence becoming
    // `undefined`). Same reasoning as the two list-alias helpers above:
    // the value is a `SmeltUnknown` on both sides, and the helper adapts
    // one erased spelling to the other. Proven in
    // `optional_unknown_read_is_a_boundary` below.
    smelt_codegen_rust::OPTIONAL_UNKNOWN_OR_UNDEFINED_FN,
    // Its sibling for an erased `T | null | undefined`
    // (`Option<Option<SmeltUnknown>>` to `SmeltUnknown`, each absence its own
    // tag). The value is the erased carrier on both sides, as above; proven
    // in `nullish_unknown_read_is_a_boundary` below.
    smelt_codegen_rust::NULLISH_UNKNOWN_OR_UNDEFINED_FN,
    // A widened class's conversion of one object between two of its
    // instantiations (`smelt_codegen_rust::WIDENED_VIEW_MARKERS`): the per-field
    // adapters, the view trait and impl, the per-instantiation view test.
    // The object is read at type arguments it was not built with, and the
    // erased carrier is the only value both instantiations can name. Proven
    // in `widened_view_conversion_is_a_boundary` below.
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[0],
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[1],
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[2],
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[3],
    // The hoisted erased-record-to-class conversion
    // (`fn __smelt_from_unknown_record_<n>(smelt_value: SmeltUnknown) -> T`,
    // `EmitContext::record_conversion_helpers` in codegen). It is the
    // inverse adapter where an ERASED value is recovered as a typed class,
    // the erased side being the value that arrives, so its parameter is
    // `SmeltUnknown` by definition. Until the helper existed the identical
    // conversion was spelled inline at every site as
    // `match (v).into_smelt_unknown() { .. }` and classified here through
    // that marker; hoisting it (Hono's crate shrank 57 MB -> 12 MB) left the
    // signature as the one line newly naming `SmeltUnknown`. The prefix
    // keeps the classification the conversion had inline and no more:
    // an ordinary function taking `SmeltUnknown` stays avoidable. Proven in
    // `record_conversion_helper_is_a_boundary` below.
    smelt_codegen_rust::RECORD_CONVERSION_HELPER_PREFIX,
    // An untyped `JSON.parse(text)`: the result is whatever the TEXT holds
    // (`null`, a number, a string, an array or an object), known only when
    // the text is parsed, which is the "JSON values" boundary CLAUDE.md
    // names. A source that knows the shape writes `JSON.parse<T>` or
    // `as T`, which lower to a typed target and never reach this adapter
    // with an erased result. Proven in `untyped_json_parse_is_a_boundary`.
    boundary::JSON_PARSE_CALL,
    // A `node:sqlite` ROW read (`statement.all(..)` / `statement.get(..)`):
    // the row's columns are whatever the SQL text selects, decided when the
    // statement runs — `SELECT *` over a table another program altered
    // answers columns no compile-time type names — so a row is the same
    // run-time document `JSON.parse` returns, and a source that knows the
    // shape narrows it (`as TodoRow[]`). Statement PARAMETERS are not on
    // this list: they bind at their own Rust types (`SmeltSqliteBind`), so
    // an erased parameter still counts as avoidable. Proven in
    // `sqlite_row_read_is_a_boundary`.
    boundary::SQLITE_ALL_CALL,
    boundary::SQLITE_GET_CALL,
    boundary::INTO_TRAIT,
    boundary::INTO_METHOD,
    // The live twin of `into_smelt_unknown` for a typed `Map`/`Set`: the
    // same typed-to-erased crossing (the value leaves typed code at exactly
    // the site the snapshot adapter used), only the erased object answers
    // from the typed store instead of a copy. Proven in
    // `live_container_erasure_is_a_boundary`.
    boundary::INTO_LIVE_METHOD,
    // The erasure of a lifted `T` inside its generic body: the site that
    // spelled `(value).into_smelt_unknown()`, now dispatched through
    // `SmeltFromUnknown` so a record bound to `T` erases to a live view of
    // itself instead of a snapshot. The same crossing at the same site.
    // Proven in `shared_type_param_erasure_is_a_boundary`.
    boundary::INTO_SHARED_METHOD,
    boundary::TO_METHOD,
    boundary::JS_TYPEOF,
    // `typeof` over an erased value reads that value's runtime tag: the same
    // runtime-narrowing boundary `js_typeof`/`tag_check` name, just factored
    // into one prelude helper instead of an inlined `match` per site (see
    // `FunctionEmitter::typeof_str_expr`). The nine-arm table it replaced was
    // classified here through its `SmeltUnknown::Function` arm; keeping the
    // call site classified the same way is what makes the two spellings
    // comparable across a baseline diff. `typeof` over a CONCRETE union does
    // not reach this marker -- it stays an inline per-member match and names
    // no `SmeltUnknown` at all. Proven in `erased_typeof_call_is_a_boundary`.
    boundary::TYPEOF_CALL,
    // `ToNumber` of an erased value: which conversion runs is decided by the
    // value's runtime tag. The inline table a program without converting
    // objects emits is classified here through its last arm, the
    // `SmeltUnknown::Function` and `Promise` tags that answer `NaN`. A program
    // with a `valueOf` calls this helper at the same site, for the same
    // operand, and is classified the same way. A number conversion of a
    // concrete value names no `SmeltUnknown`. Proven in
    // `erased_number_conversion_call_is_a_boundary`.
    boundary::UNKNOWN_TO_NUMBER_CALL,
    // A typed function handed to code without types: the function that forwards
    // to it takes a list of erased values, which is the ABI of that code. The
    // text it replaced named `SmeltUnknown::Function` at the same place. Proven in
    // `erased_function_call_is_a_boundary`.
    boundary::ERASE_FUNCTION_CALL,
    // An erased value read at a declared type. Each was a `match` over the tags
    // at every place, classified here through its `SmeltUnknown::Function` arm or
    // the `into_smelt_unknown()` of its operand. The call is the same test of the
    // same operand. Proven in `erased_read_calls_are_a_boundary`.
    boundary::UNTYPED_READ,
    boundary::ERASED_TRUTH_CALL,
    boundary::ERASED_CALLABLE_CALL,
    boundary::TYPED_CALLABLE_CALL,
    boundary::ERASE_CALLABLE_CALL,
    boundary::CALLABLE_HANDLE_CALL,
    // What a call answered, read at the type the checker claims for it: the value is
    // looked at when it is there, and one of another type throws. A conversion of the
    // same answer is classified here through its `SmeltUnknown::Function` arm; the check
    // has no arm for what it refuses. A temporary that holds the answer first is a line
    // of its own and stays avoidable. Proven in `claimed_read_is_a_boundary`.
    boundary::REFUSE_CLAIM_CALL,
    boundary::TAG_CHECK,
    boundary::UNKNOWN_IS_PREFIX,
    // The exception-payload ABI (`crates/smelt-codegen-rust/src/thrown.rs`).
    // `throw` accepts any JavaScript value, a `catch` binding has no static
    // type, and every fallible generated function shares one error channel
    // (`Result<T, Box<dyn Error>>`) — including erased callbacks, whose
    // signature is fixed crate-wide and so cannot mention a caller-specific
    // error type. `smelt_throw`/`smelt_thrown_value` are therefore explicit
    // boundary adapters entering and leaving that channel, exactly the
    // "erased interop" case, not avoidable program-storage erasure. Proven in
    // `crates/smelt-codegen-rust/src/tests/thrown_tests.rs`
    // (`one_channel_carries_structurally_unrelated_payloads`), which sends a
    // field-bearing record and a bare string through one function's channel on
    // a run-time branch and recovers both at a single `catch`: no concrete
    // type, generated union arm, or scoped generic can express that.
    boundary::THROW_CALL,
    boundary::THROWN_VALUE_CALL,
    // A `yield` resuming on the command its consumer sent: the expression's
    // value is whatever the consumer passed to `next(v)`, typed by the
    // generator's declared `TNext`. It is `SmeltUnknown` exactly when the
    // source declares that `unknown` (`Generator<number, string, unknown>`,
    // es-toolkit's specs): `next(v)` then accepts any value from any caller,
    // the source-`unknown` boundary, and no concrete type, union arm or
    // scoped generic can carry it (a generator with a typed `TNext` resumes at
    // that type and has no `SmeltUnknown` here). The same line also forwards
    // a `throw()`'s error box. Before the `Throw` command carried the error
    // channel's `Box<dyn Error>` (#578) this line matched `smelt_throw(`
    // above by accident; the marker names the boundary it really is.
    // Proven in `generator_resume_is_a_boundary` (`tests.rs`).
    boundary::GENERATOR_RESUME,
    // The value a `finally` holds while its clause runs on an exceptional
    // exit (`smelt_mir::PENDING_THROWN_LOCAL`, see `lower_try_catch`): the
    // same exception payload as the two adapters above, parked between
    // the handler and the rethrow, plus its `undefined` initialization
    // before the `try`. The clause is shared by every exit, so the value
    // is whatever the guarded body threw. Proven in example 181
    // (`rethrowThrough`: two throws through one
    // clause) and in `pending_thrown_value_is_a_boundary` below.
    smelt_mir::PENDING_THROWN_LOCAL,
    // The panic-recovery exception payload
    // (`crates/smelt-codegen-rust/src/thrown.rs`,
    // `runtime/thrown.rs`). When a call inside a `try` is not
    // statically known to throw, its handler is emitted as a
    // `catch_unwind`; the recovered panic message has no Smelt payload, so
    // the value the `catch` observes is rebuilt as the branded `Error`
    // record `{ __smelt_error: "Error", message }` — the SAME record
    // `smelt_thrown_value` synthesizes for a foreign error, whose ABI is
    // already a boundary above. `throw` accepts any JavaScript value and a
    // `catch` binding has no static type (TypeScript types it `unknown`), so
    // no concrete struct, generated union arm, or scoped generic can carry
    // it. Matching the *message binding* rather than the record shape keeps
    // this to the recovery site: an ordinary `new Error(msg)` record built
    // from program values is unaffected and stays classified as it was.
    // Proven in `panic_recovery_payload_is_a_boundary` below.
    boundary::THROWN_STRING,
    // `.slice()` on an erased receiver (a generic `T` / `unknown` value that
    // may be an array, string, or a typed-array/array-buffer marker at
    // runtime) emits a `smelt_slice_value` tag match that dispatches on the
    // `SmeltUnknown` variant — a genuine runtime-narrowing boundary. A
    // concrete type is unavailable precisely because the receiver is erased,
    // so this is a boundary adapter, not avoidable program-storage erasure.
    boundary::SLICE_VALUE,
    // The erased callable-object ABI. A TypeScript interface with call
    // signatures lowers to a record whose synthetic `__smelt_call` slot
    // holds the underlying callable; when the interface declares several
    // overloads, that ONE slot cannot be typed by any of them (see
    // `ModuleBuilder::overloaded_call_signature_slot_type`) — which overload
    // runs is decided by the callee inspecting the runtime argument values,
    // e.g. es-toolkit's `curry` comparing an argument against its
    // placeholder sentinel. So the slot, the adapters that read it, and the
    // values that flow through it are a genuine dynamic boundary in the
    // "values inspected through runtime narrowing" sense, not avoidable
    // program-storage erasure: no concrete Rust `Fn`, generated union arm,
    // or scoped generic can carry two overloads of different shape at once.
    // Proven in `erased_callable_object_slot_is_a_boundary` below and in
    // `crates/smelt-codegen-rust/src/tests/the `emit_*_tests.rs` files`
    // (`ambiguous_same_arity_call_signatures_answer_the_erased_call_result`,
    // `call_beyond_every_declared_overload_arity_keeps_its_arguments`,
    // `same_arity_call_signatures_are_selected_by_argument_type`).
    boundary::CALL_SLOT,
    // The JavaScript `this` receiver channel
    // (`smelt_push_this`/`smelt_this`/`smelt_bind_this`, emitted for
    // `ExprKind::ThisRead` and `ExprKind::BindThis`). `this` is supplied by
    // the CALL, not by the definition site: the same plain function sees a
    // different receiver depending on whether it was reached as
    // `object.method()`, `fn.call(thisArg, ..)`, `fn.apply(thisArg, ..)`,
    // `fn.bind(thisArg)()`, or a bare `fn()`. The source states no type for
    // it either -- every corpus site spells `this: any` or `this: unknown`
    // -- and the value is then inspected through runtime narrowing
    // (`match smelt_this() { SmeltUnknown::Object(map) => .. }`), which is
    // the "values inspected through runtime narrowing" case verbatim. No
    // concrete struct, generated union arm, or scoped generic can carry it:
    // one erased callable is reachable from arbitrarily many unrelated
    // receiver types at runtime, and the callable's Rust signature is fixed
    // when it is created, before any of them is known. `smelt_frame_this` is
    // the same channel value, taken once at frame entry
    // (`let smelt_frame_this = smelt_take_this();`) so a nested call cannot
    // clobber it and a plain call can reset the channel to `undefined`;
    // every `this` read and every lexical arrow's captured `this` is a copy
    // of it. Proven in `this_receiver_channel_is_a_boundary` below.
    boundary::FRAME_THIS,
    boundary::PUSH_THIS_CALL,
    boundary::PUSH_THIS_LAZY_CALL,
    boundary::THIS_CALL,
    boundary::BIND_THIS_CALL,
    // A non-coercing `Number.isNaN`/`isFinite`/`isInteger`/`isSafeInteger`
    // over an erased operand (`smelt_erased_number_is`): the predicate's
    // whole answer is the runtime tag of a value whose static type is
    // `unknown` (es-toolkit's `isEqualsSameValueZero(value: unknown, ..)`),
    // which is the "values inspected through runtime narrowing" case
    // verbatim. A concretely typed operand is tested as its `f64`, so no
    // concrete type, union arm or scoped generic could replace the tag test.
    // Proven in `erased_number_predicate_is_a_boundary` below.
    boundary::ERASED_NUMBER_IS,
    // The erased class-prototype slot
    // (`crates/smelt-codegen-rust/src/class_proto.rs`). A generated class
    // keeps its concrete struct and its precisely typed inherent methods;
    // `__smelt_proto_entries` exists ONLY so that an instance which has
    // already crossed into erased code can still answer a method read.
    // That read is `smelt_get_object_field(&map, "has")` — a member looked
    // up by STRING NAME on a value whose static type is `unknown`. No
    // concrete Rust type can represent it: the set of a class's methods
    // reached by runtime name is not a struct field, not a generated union
    // arm, and not a scoped generic — the consumer (e.g. es-toolkit's
    // `memoize`, whose `cache` parameter is a dynamic bag) never names the
    // class at all. Each adapter is exactly the explicit boundary shim the
    // policy calls for: `SmeltFromUnknown` in, the real typed method in the
    // middle, an erased result out. Proven in
    // `erased_class_prototype_slot_is_a_boundary` below and executed by
    // `crates/smelt-codegen-rust/tests/runtime_tiers/erased_class_method_runtime.rs`.
    boundary::PROTO_ENTRIES_LOCAL,
    boundary::PROTO_ENTRIES,
    // The same slot on the class's ONE prototype object
    // (`class_proto::class_prototype_methods_fn`): the methods every
    // instance, clone and `Object.create(C.prototype)` object reaches by
    // runtime name, each a `this`-taking erased function whose receiver is
    // recovered through `SmeltFromUnknown` from the dynamically scoped
    // `this` (itself a boundary, above). The read is by string name on an
    // erased value, exactly as for `__smelt_proto_entries`; the builder
    // only moves the slot from each instance to the prototype. Proven in
    // `erased_class_prototype_slot_is_a_boundary` below.
    boundary::PROTOTYPE_METHODS,
    // An instance's own-property methods (`class_proto::class_own_methods_method`,
    // decision F of `docs/design/decisions-2026-12.md`): the arrow fields
    // lowered as typed methods, each listed for the erased view as the own
    // enumerable key JavaScript gives it. The list exists ONLY for an
    // instance that has crossed into erased code (`Object.keys`, spread,
    // `JSON.stringify`, a read by runtime name), exactly as for
    // `__smelt_proto_entries`; the typed calls never touch it. Proven in
    // `erased_class_prototype_slot_is_a_boundary` below.
    boundary::OWN_METHODS,
    // The canonical erased property read (`smelt_get_unknown_field`):
    // a member looked up by STRING NAME on a value whose static type is
    // `unknown` (or an optional / union receiver that erases to it), which
    // dispatches on the `SmeltUnknown` variant at runtime — an object's own
    // entries, an array's named-property side table, a function's property
    // bag, the `Object.prototype` fallback. That is the "values inspected
    // through runtime narrowing" case verbatim: the receiver's shape is
    // decided by the value, so no concrete struct field, generated union
    // arm, or scoped generic can name the member ahead of time. Proven in
    // `erased_property_read_is_a_boundary` below.
    boundary::GET_UNKNOWN_FIELD_CALL,
    // Its write-side twin: a property written THROUGH an already-erased
    // receiver (`this` erased by the receiver channel, a source `unknown`, an
    // erased local), `match &mut receiver { SmeltUnknown::Object(smelt_map)
    // => put, SmeltUnknown::Array(..) => named property, SmeltUnknown::Function
    // (..) => function property, other => fresh object }`. The receiver's kind
    // is decided by the value, as for the read, and the value written must
    // enter the carrier because the receiver holds only carrier values: its
    // `SmeltUnknown::Number(..)` is the write's adapter, not storage of its
    // own. The emitter writes this dispatch only for a receiver whose static
    // type is already erased (`emitter/control_flow/assign.rs`); the
    // receiver's own erasure is judged where it is declared. A write to a
    // TYPED receiver is a field assignment and never reaches this marker, so
    // an erased value stored into a typed field stays avoidable. Proven in
    // `erased_receiver_property_write_is_a_boundary`; the emitted text is
    // pinned to the marker in `self_aliasing_unknown_field_assignment_
    // evaluates_value_before_borrow` (smelt-codegen-rust).
    boundary::ERASED_PROPERTY_WRITE,
    // The ambient global object (`crates/smelt-codegen-rust/src/thrown.rs`,
    // `runtime/object_model.rs`). JavaScript's global object is an open
    // property bag that the program AND its host write to
    // (`Object.assign(globalThis, {..})`, a host-injected
    // `declare const X`), so which members it holds is a run-time fact of
    // whatever ran before the read: no struct, generated union arm or
    // scoped generic can describe it. Every reference is the one shared
    // erased record, and `smelt_unknown_assign` is the in-place
    // `Object.assign` onto it. Proven in
    // `global_object_members_are_run_time_facts` below.
    boundary::GLOBAL_OBJECT_CALL,
    boundary::UNKNOWN_ASSIGN_CALL,
    // An error record's `cause` slot. ES2022 types it `cause?: unknown`,
    // and that spelling is the canonical source-level dynamic boundary: the
    // value is whatever the program chose to attach to the error, so it is
    // the thrown-value channel's payload seen from the error object rather
    // than program storage with a knowable shape. No concrete type,
    // generated union arm, or scoped generic can carry it — the same
    // reasoning that keeps `smelt_throw`/`smelt_thrown_value` a boundary
    // above, and the reason the slot is declared `Type::Unknown` at exactly
    // one place (`ERROR_MARKER_FIELDS` in
    // `smelt-frontend-ts/src/lowering/decls/super_call.rs`, whose docstring
    // spells out why the other three `Error` slots must NOT erase).
    //
    // Deliberately narrow: the marker is the field-shaped text `cause:
    // SmeltUnknown`, so it matches the slot's declaration and the value
    // written into it and nothing else. An erased local, an erased
    // parameter, or a `Vec<SmeltUnknown>` next to it stays avoidable, which
    // is what `error_cause_slot_is_a_boundary` below proves. Without this
    // rule every `class X extends Error` carried two avoidable lines it can
    // never remove (the injected slot in each constructor's `this`
    // literal), which kept `Error` subclasses out of the zero-erasure
    // examples corpus.
    //
    // An error owns a `cause` only where its options gave one, so the field of
    // an error class is stored as an optional one. These two markers are that
    // declaration, its whole type included.
    boundary::ERROR_CAUSE_FIELD,
    boundary::OPTIONAL_ERROR_CAUSE_FIELD,
    boundary::KEPT_ERROR_CAUSE_FIELD,
    // Handing a value to the JSON serializer. `JSON.stringify` is specified
    // by ECMA-262, not by serde: an integral number has no fraction, a
    // non-finite number is `null`, an `undefined`/function/symbol property
    // is omitted, key order is insertion order, and a byte view serializes
    // as its element indices. Every one of those rules lives in
    // `smelt_json_stringify` (mirroring `Serialize for SmeltUnknown`), so the emitter erases the value at this
    // one call site and lets that impl decide — for a union, whose arm is
    // only known at run time, it is the ONLY place the per-arm answer can
    // be decided at all.
    //
    // That makes the erasure an explicit boundary adapter into the "JSON
    // value" boundary the policy names, not program storage: the tagged
    // value exists for the duration of one call and is never read back as
    // data. The marker is the adapter call itself (`smelt_json_stringify(&`,
    // the runtime JSON writer that applies those rules and quotes strings
    // over their code units),
    // so a `Vec<SmeltUnknown>` or an erased local NEXT to it stays
    // avoidable — proven by `json_serializer_argument_is_a_boundary`.
    boundary::JSON_TO_STRING,
    // `instanceof HostClass` against a DYNAMIC or erased-class operand
    // (`crates/smelt-codegen-rust/src/emitter/instance_of.rs`, the
    // `host_instance_markers` arm). Every modeled host object whose
    // identity has to survive erasure — `Request`, `DataView`,
    // `SharedArrayBuffer`, `DOMException`, `WeakMap`, the boxed primitive
    // wrappers — carries a dedicated `__smelt_*` brand key, and this arm is
    // the one place that reads it back: the operand's static type says only
    // "some erased value", so the class is recovered from the value's own
    // brand at run time. That is the policy's "values inspected through
    // runtime narrowing" case verbatim, and it is the same guard the
    // emitter already spells through `tag_check` / `smelt_unknown_is_` for
    // the primitive tags — the host brands were the one family whose guard
    // was still inlined, so it was classified as program storage.
    //
    // The canonical erased operand is a `catch` binding: TypeScript types
    // one `unknown` by its own rule, so `catch (e) { if (e instanceof
    // DOMException) .. }` is the idiomatic — and only — way a program reads
    // a host error's brand, and no concrete type, generated union arm, or
    // scoped generic can carry it (the same reasoning that makes
    // `smelt_throw` / `smelt_thrown_value` a boundary above).
    //
    // Deliberately narrow, like the `cause` rule: the marker is the guard's
    // own shape — the match guard on the `value` binding this arm (and only
    // this arm) introduces, probing a `__smelt_`-prefixed brand key. It
    // matches both spellings the arm emits, the plain
    // `SmeltUnknown::Object(value)` and the `Option` receiver's
    // `Some(SmeltUnknown::Object(value))`, and nothing else: the prelude's
    // own brand probes bind `map`, `object`, `entries` or `record`, never
    // the guard's reserved `smelt_value`, and they are classified as prelude
    // regardless. An erased
    // local, an erased parameter, or a `Vec<SmeltUnknown>` beside the guard
    // stays avoidable, and an `instanceof` over a CONCRETE operand does not
    // reach here at all: it folds to a `true`/`false` literal naming no
    // `SmeltUnknown`. Proven by
    // `host_brand_instanceof_guard_is_a_boundary` below.
    boundary::MARKER_TEST,
    // `instanceof ErrorClass` against an erased operand — the sibling of
    // the rule directly above, and the case a `catch` binding IS. A
    // JavaScript error value carries its class in the `__smelt_error` brand
    // slot (`crates/smelt-codegen-rust/src/thrown.rs`), and
    // `error instanceof RangeError` is lowered to a guard that reads that
    // slot back and compares it against the class and its bases.
    //
    // TypeScript types a `catch` binding `unknown` by its own rule, so this
    // is not merely the idiomatic way a program identifies a thrown error —
    // it is the ONLY way, and the value it inspects arrives on the
    // exception channel whose payload ABI is already a boundary above
    // (`smelt_throw` / `smelt_thrown_value`, which carry a branded record
    // and a bare string down one `Result<_, Box<dyn Error>>` on a run-time
    // branch). No concrete type, generated union arm, or scoped generic can
    // carry that, and the class is recovered from the value rather than
    // from any static fact about it.
    //
    // Narrow like its sibling: the marker is the brand PROBE inside the
    // guard, so it matches this lowering and nothing else — an erased local
    // beside it stays avoidable, and an `instanceof` over a concrete class
    // receiver folds to a literal that names no `SmeltUnknown` at all.
    // Proven by `error_brand_instanceof_guard_is_a_boundary` below.
    boundary::ERROR_BRAND_TEST,
    // `instanceof UserClass` against an erased operand — the same guard for
    // a SOURCE class. An erased class instance records its class in the
    // hidden `__smelt_class` provenance marker (stamped by the struct
    // erasure), and `e instanceof UnsupportedPathError` is lowered to a
    // guard reading that marker back and comparing it against the class
    // and every generated class extending it
    // (`erased_user_class_instance_of_expr`). The canonical operand is
    // again a `catch` binding: `unknown` by TypeScript's own rule, arriving
    // on the exception channel, and narrowed by nothing but this runtime
    // test — no concrete type, union arm, or scoped generic can carry a
    // thrown value of a class the catch site does not name. Narrow like its
    // siblings: the marker is the probe inside the guard's own
    // `smelt_value` binding. Proven by `user_class_instanceof_guard_is_a_boundary`.
    boundary::CLASS_BRAND_TEST,
    // The write-through setter of a reference class's erased view
    // (`crates/smelt-codegen-rust/src/emitter/view_write_through.rs`). Its
    // `SmeltUnknown` parameter is the value an ERASED property write
    // (`this.match = m` with `this` erased) stored on the view: the write
    // site has only the erased carrier, and the setter is the adapter that
    // converts it back to the field's own declared type before assigning.
    // It is the inbound mirror of `into_smelt_unknown` -- a boundary
    // adapter by construction -- and no concrete type, union arm, or scoped
    // generic can carry "whatever an erased write stored under this key",
    // since one view receives writes for every field through one entry.
    // Proven by `view_write_through_setter_is_a_boundary`.
    boundary::SET_FIELD_FN,
    // The read mirror of the setter above
    // (`view_write_through::reference_callable_field_getter_method_text`):
    // the CURRENT value of a callable own field, erased, for a member read
    // through a snapshot view (a method call through an interface record
    // projected from an erased instance, whose field the callee may have
    // replaced since the view was built -- Hono's `SmartRouter.match`
    // rebinding itself). It answers a key chosen at runtime by the reader
    // with one of several differently typed fields through one entry, so
    // no concrete type, union arm, or scoped generic can carry the result;
    // it is the `into_smelt_unknown` of one field on demand. Proven by
    // `live_callable_field_getter_is_a_boundary`.
    boundary::GET_CALLABLE_FIELD_FN,
    // The live member read that asks that getter first (the prelude's
    // `smelt_live_member`), called from a receiver-bound record slot.
    boundary::LIVE_MEMBER_CALL,
    // An ERASED callable (`SmeltErasedFunction`, the value of a function
    // typed `any`/`(...args: unknown[]) => unknown` or one erased interop
    // handed back) narrowed into a typed callable slot. The adapter forwards
    // the slot's arguments into the erased argument vector and extracts the
    // erased result; the callee's own parameter and return types were erased
    // before the value reached this line, so no struct, union or generic in
    // scope can name them. The erasure is the source value's, not this
    // adapter's: a typed source takes the typed adapter, which never writes
    // this marker (it binds `smelt_adapted`). Proven in
    // `erased_callable_narrowing_is_a_boundary`.
    boundary::ERASED_CALLABLE_NARROWING,
    // A Python value of no static type read at a declared type: a runtime
    // check of a value the source itself typed `Any` or `object`. The store
    // that makes such a value is not a boundary: it is counted where it is
    // made, as a `SmeltUnknown::Number(..)` is. Proven in
    // `python_values_are_counted_as_erased`.
    smelt_codegen_rust::PYTHON_VALUE_READ_FN,
    smelt_codegen_rust::PYTHON_TESTED_READ_FN,
    // The named crossings between a Python value and the erased runtime, each
    // rendered by one function that records its reason
    // (`codegen::python_value::python_value_crossing`).
    smelt_codegen_rust::PYTHON_VALUE_INTO_ERASED_FN,
    smelt_codegen_rust::PYTHON_VALUE_INTO_JS_FN,
    smelt_codegen_rust::PYTHON_VALUE_FROM_ERASED_FN,
];

/// Whether the token at `token` is a tag PATTERN (`SmeltUnknown::Number(v) =>`,
/// `SmeltUnknown::Null | ..`, `Some(SmeltUnknown::Array(xs)) =>`, `if let
/// SmeltUnknown::Object(o) = ..`, `matches!(v, SmeltUnknown::Function(_))`).
///
/// A pattern does not erase a value: it tests the runtime tag of a value
/// erased elsewhere, whose erasure is counted at that value's own type or
/// constructor token. Its class is therefore not decided by its own span: on
/// a line holding a boundary marker it keeps the class the line method gave
/// it (legitimate), and on a line with none it is avoidable like every other
/// token there ([`classify_program_occurrences`] only asks on marker lines).
fn is_tag_pattern(line: &str, token: &Range<usize>) -> bool {
    let rest = &line[token.end..];
    let Some(after_path) = rest.strip_prefix("::") else {
        return false;
    };
    let variant_len = after_path
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .unwrap_or(after_path.len());
    if variant_len == 0 {
        return false;
    }
    let mut tail = &after_path[variant_len..];
    if tail.starts_with('(') {
        let Some(close) = balanced_close(tail) else {
            return false;
        };
        tail = &tail[close.saturating_add(1)..];
    }
    let next = tail.trim_start_matches(')').trim_start();
    let before = line[..token.start].trim_end();
    next.starts_with("=>")
        || (next.starts_with('|') && !next.starts_with("||"))
        || (before.ends_with('|') && !before.ends_with("||"))
        || next.starts_with("if ")
        || before.ends_with("if let")
        || before.ends_with("while let")
        || (before.ends_with("Some(") && next.starts_with('=') && !next.starts_with("=="))
        || (before.ends_with(',') && before.contains("matches!("))
}

/// Offset of the `)` closing the `(` that `text` starts with.
fn balanced_close(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, ch) in text.char_indices() {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// Every span the boundary markers of `line` govern.
///
/// Each marker governs its reach ([`LineSyntax::reach_of`]). When that reach is
/// a `let` binding (`let smelt_src = value.into_smelt_unknown();`), the local
/// holds the boundary value, so each later use of its name on the line is a
/// marker too: `match smelt_src { SmeltUnknown::Null => .. }` tests that same
/// value. Only the line's own text is followed, never another line's.
fn governed_spans(
    line: &str,
    syntax: &LineSyntax,
    markers: Vec<Range<usize>>,
) -> Vec<Range<usize>> {
    let mut pending = markers;
    let mut built: Vec<&str> = Vec::new();
    let mut followed: Vec<&str> = Vec::new();
    let mut governed = Vec::new();
    while let Some(marker) = pending.pop() {
        // The local a marker crosses whole (`SmeltUnknown::Function(smelt_method)`,
        // `smelt_x.into_smelt_unknown()`) was built as the boundary value: its
        // `let` statement earlier on the line is that value's construction.
        if let Some(name) = crossed_local(line, &marker)
            && !built.contains(&name)
            && let Some(binding) = let_statement_of(line, syntax, name, marker.start)
        {
            built.push(name);
            pending.push(binding);
        }
        let reach = if STATEMENT_MARKERS.contains(&&line[marker.clone()]) {
            syntax.statement_of(&marker)
        } else {
            syntax.reach_of(line, &marker)
        };
        if let Some((name, after)) = let_binding(line, &reach.item)
            && !followed.contains(&name)
        {
            followed.push(name);
            pending.extend(word_occurrences(line, name, after));
        }
        governed.extend(reach.spans);
        if pending.is_empty() {
            pending.extend(helpers_of_the_boundary(line, syntax, &governed, &mut built));
        }
    }
    governed
}

/// `let` statements whose bound local is used on the line, and only inside
/// `governed` spans: a helper that exists to serve the boundary expression
/// (the decoding closure `let smelt_to_item = |smelt_value: SmeltUnknown| ..;`
/// applied to each element a boundary conversion recovers).
///
/// Every use must be governed: a local that also reaches ordinary code is
/// judged at its own tokens.
fn helpers_of_the_boundary<'line>(
    line: &'line str,
    syntax: &LineSyntax,
    governed: &[Range<usize>],
    built: &mut Vec<&'line str>,
) -> Vec<Range<usize>> {
    let inside = |span: &Range<usize>| {
        governed
            .iter()
            .any(|each| each.start <= span.start && span.end <= each.end)
    };
    let mut helpers = Vec::new();
    for (start, _) in line.match_indices("let ") {
        let keyword = start..start.saturating_add(3);
        if inside(&keyword) {
            continue;
        }
        let element = syntax.reach_of(line, &keyword).item;
        let Some((name, after)) = let_binding(line, &element) else {
            continue;
        };
        if built.contains(&name) {
            continue;
        }
        let uses = word_occurrences(line, name, after);
        if !uses.is_empty() && uses.iter().all(inside) {
            built.push(name);
            helpers.push(keyword);
        }
    }
    helpers
}

/// The local a marker at `marker` takes as its whole operand, if any:
/// `MARKER(name)` / `MARKER(&name)` / `MARKER(name.clone())` for a marker
/// spelled as a call or a tag path, or `name.into_smelt_unknown()` /
/// `name.clone().into_smelt_unknown()` for the adapter method.
fn crossed_local<'line>(line: &'line str, marker: &Range<usize>) -> Option<&'line str> {
    let is_ident = |ch: char| ch.is_ascii_alphanumeric() || ch == '_';
    let text = &line[marker.clone()];
    if text.starts_with('.') || line[..marker.start].ends_with('.') {
        let called = line[..marker.start].strip_suffix('.')?;
        let receiver = called.strip_suffix(".clone()").unwrap_or(called);
        let start = receiver
            .rfind(|ch: char| !is_ident(ch))
            .map_or(0, |at| at.saturating_add(1));
        let name = &receiver[start..];
        let bare = !receiver[..start].ends_with(['.', ':', ')']);
        return (bare && !name.is_empty()).then_some(name);
    }
    let argument = if text.ends_with('(') {
        &line[marker.end..]
    } else {
        line[marker.end..].strip_prefix('(')?
    };
    let rest = argument.strip_prefix('&').unwrap_or(argument);
    let end = rest.find(|ch: char| !is_ident(ch)).unwrap_or(rest.len());
    let name = &rest[..end];
    let past_name = &rest[end..];
    let after = past_name.strip_prefix(".clone()").unwrap_or(past_name);
    (!name.is_empty() && after.starts_with(')')).then_some(name)
}

/// The span of a `let name` statement before `before` on the line, as a
/// marker span: the `let` keyword through the name. A closure's first
/// parameter `|name: T|` binds the same way and yields the opening `|`, so
/// the closure that receives the value is what it governs.
fn let_statement_of(
    line: &str,
    syntax: &LineSyntax,
    name: &str,
    before: usize,
) -> Option<Range<usize>> {
    let head = &line[..before];
    ["let ", "let mut "]
        .iter()
        .find_map(|keyword| {
            let pattern = format!("{keyword}{name}");
            head.match_indices(&pattern)
                .map(|(start, _)| start..start.saturating_add(pattern.len()))
                .filter(|span| {
                    let next = line.as_bytes().get(span.end).copied();
                    !next.is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                        && let_binding(line, &syntax.reach_of(line, span).item)
                            .is_some_and(|(bound, _)| bound == name)
                })
                .last()
        })
        .or_else(|| {
            // A closure parameter (`move |smelt_error: &SmeltUnknown| ..`) binds
            // the local the same way a `let` does.
            let pattern = format!("|{name}:");
            // The marker span is the opening `|`, so it governs the whole closure.
            head.rfind(&pattern)
                .map(|start| start..start.saturating_add(1))
        })
}

/// The name a `let` statement spanning `element` binds, and the offset just
/// past the statement, if `element` is one.
fn let_binding<'line>(line: &'line str, element: &Range<usize>) -> Option<(&'line str, usize)> {
    let text = line.get(element.clone())?;
    let binding = text.trim_start().strip_prefix("let ")?;
    let rest = binding.strip_prefix("mut ").unwrap_or(binding);
    let end = rest
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    (!name.is_empty() && name != "_").then_some((name, element.end))
}

/// Spans of `name` as a whole word in `line` at or after `from`.
fn word_occurrences(line: &str, name: &str, from: usize) -> Vec<Range<usize>> {
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let bytes = line.as_bytes();
    line.get(from..)
        .into_iter()
        .flat_map(|rest| rest.match_indices(name))
        .map(|(offset, _)| from.saturating_add(offset))
        .filter(|&start| {
            let end = start.saturating_add(name.len());
            let before = start.checked_sub(1).and_then(|at| bytes.get(at)).copied();
            !before.is_some_and(is_word) && !bytes.get(end).copied().is_some_and(is_word)
        })
        .map(|start| start..start.saturating_add(name.len()))
        .collect()
}

/// Byte spans of every boundary marker on `line`.
///
/// See [`classify_occurrences`] rule 2 for what a marker governs, and the
/// comments on [`BOUNDARY_MARKERS`] for why each one is a boundary.
/// Markers that name a whole generated construct by one of its parts, so each
/// governs the top-level statement it sits in rather than its own item:
/// - the widened-view items (`fn smelt_root(&self)` names the view trait or
///   impl its siblings `fn smelt_erase(&self) -> SmeltUnknown` belong to);
/// - the panic-recovery payload (`SmeltUnknown::String(__smelt_error ..)` is
///   the message field of the branded `Error` record the `catch` observes, and
///   the record's other fields are that same payload);
/// - the symbol-key inverse (`smelt_own_symbol_key_value` runs per key inside
///   the iterator chain that collects the symbol VALUES into the statement's
///   list).
const STATEMENT_MARKERS: [&str; 6] = [
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[0],
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[1],
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[2],
    smelt_codegen_rust::WIDENED_VIEW_MARKERS[3],
    boundary::THROWN_STRING,
    boundary::OWN_SYMBOL_KEY_VALUE,
];

/// The byte spans of every boundary marker on `line`: each
/// [`BOUNDARY_MARKERS`] match, plus the snapshot declaration of an
/// update-expression temp that is itself erased.
pub(super) fn boundary_marker_spans(line: &str) -> Vec<Range<usize>> {
    /// The snapshot declaration of an update-expression temp (see below).
    const UPDATE_SNAPSHOT: &str = "let __smelt_update_tmp";
    let mut spans: Vec<Range<usize>> = BOUNDARY_MARKERS
        .iter()
        .flat_map(|marker| {
            line.match_indices(marker)
                .map(|(start, text)| start..start.saturating_add(text.len()))
        })
        .collect();
    // A JavaScript update-expression (`x++`/`++x`) used as a value snapshots its
    // result into a `__smelt_update_tmp` local so the store can run inside the
    // current block without the enclosing expression re-reading the mutated
    // target. That temp's type is whatever the update target's type is; it is
    // `SmeltUnknown` *only* when the target is already an erased dynamic value
    // (e.g. an erased `unknown` callback parameter, as in `(v) => v++`). In that
    // case the temp is a boundary adapter carrying the dynamic value through JS's
    // prefix/postfix result semantics — a concrete type is unavailable precisely
    // because the underlying target is erased, so this is a genuine boundary, not
    // avoidable program-storage erasure. Match only the snapshot declaration
    // itself (not array-padding index uses that merely reference the temp); it
    // governs its own statement.
    let trimmed = line.trim_start();
    if trimmed.starts_with(UPDATE_SNAPSHOT) && trimmed.contains(": SmeltUnknown =") {
        let start = line.len().saturating_sub(trimmed.len());
        spans.push(start..start.saturating_add(UPDATE_SNAPSHOT.len()));
    }
    spans
}
