//! Unit tests for the `SmeltUnknown` report: classification, scanning, baseline
//! gates and rendering.

use super::classify::*;
use super::scan::*;
use super::scope::*;
use super::*;

/// The one category every erased token of `line` falls in.
///
/// The classifier answers per token (`classify_occurrences`); the tests below
/// were written when it answered per line, and each of their lines holds
/// tokens of one category only, which this asserts too: a boundary line whose
/// marker no longer covers every token on it fails here.
fn line_category(line: &str, in_prelude_helper: bool) -> Category {
    single_category(line, &classify_occurrences(line, in_prelude_helper))
}

/// [`line_category`] for a line known to be program code.
fn program_line_category(line: &str) -> Category {
    single_category(line, &classify_program_occurrences(line))
}

/// The shared category of `categories`, panicking on a mixed line.
///
/// A line with no erased token counts nothing in either method; for it this
/// answers whether a boundary marker is recognized on it, which is what the
/// line classifier used to answer.
fn single_category(line: &str, categories: &[Category]) -> Category {
    let Some(&first) = categories.first() else {
        return if boundary_marker_spans(line).is_empty() {
            Category::AvoidableErasure
        } else {
            Category::LegitimateBoundary
        };
    };
    assert!(
        categories.iter().all(|&each| each == first),
        "mixed categories {categories:?} on `{line}`"
    );
    first
}

/// A callable interface's erased `__smelt_call` slot is a boundary.
///
/// An overloaded callable interface stores every overload in one slot, so
/// the slot's type cannot be any single overload's concrete `Fn` shape —
/// which overload runs is a runtime decision made from the argument values.
/// Ordinary erased program storage with no such slot stays avoidable.
#[test]
fn erased_callable_object_slot_is_a_boundary() {
    let slot = "    _smelt_tmp_3 = { let smelt_callback = curried.__smelt_call.clone(); let smelt_adapted: ::std::rc::Rc<dyn Fn(&SmeltUnknown, &SmeltUnknown) -> SmeltUnknown> = ::std::rc::Rc::new(move |arg0: &SmeltUnknown, arg1: &SmeltUnknown| smelt_callback.call(vec![arg0.clone(), arg1.clone()])); smelt_adapted };";
    assert_eq!(
        line_category(slot, false),
        Category::LegitimateBoundary,
        "the erased callable-object call ABI is a runtime-dispatch boundary"
    );
    let storage = "    let values: SmeltList<SmeltUnknown> = SmeltList::new(Vec::new());";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "ordinary erased storage must stay avoidable"
    );
}

/// A non-coercing `Number.*` predicate over an erased value is a boundary.
///
/// `Number.isNaN(value)` with `value: unknown` answers from the value's
/// runtime tag (a string or `null` is never `NaN`), so the tag test is the
/// operation itself; the same predicate over a typed `number` emits no
/// `SmeltUnknown` at all (`f64::is_nan`). Ordinary erased storage beside it
/// stays avoidable.
#[test]
fn erased_number_predicate_is_a_boundary() {
    let predicate = "    let _smelt_tmp_2: bool = smelt_erased_number_is(&value.clone(), |smelt_value| smelt_value.is_nan());";
    assert_eq!(
        line_category(predicate, false),
        Category::LegitimateBoundary,
        "a Number.* predicate's tag test on an erased value is runtime narrowing"
    );
    let storage = "    let values: SmeltList<SmeltUnknown> = SmeltList::new(Vec::new());";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "ordinary erased storage must stay avoidable"
    );
}

/// A property read through the erased chain is a boundary.
///
/// The receiver is `unknown`, so the member is resolved by runtime
/// narrowing on the value's variant; an ordinary erased local next to it
/// stays avoidable, so the marker does not widen past the read.
#[test]
fn erased_property_read_is_a_boundary() {
    let read = "    let groups: SmeltUnknown = smelt_get_unknown_field(::std::borrow::Borrow::borrow(&smelt_match), \"groups\");";
    assert_eq!(
        line_category(read, false),
        Category::LegitimateBoundary,
        "a member looked up by name on an erased receiver is runtime narrowing"
    );
    let storage = "    let mut matches: Vec<SmeltUnknown> = Vec::new();";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "ordinary erased storage must stay avoidable"
    );
}

/// An error record's `cause` slot is a boundary.
///
/// `cause?: unknown` is the source-level `unknown` spelling itself, so the
/// slot and the value written into it are a genuine dynamic edge. The
/// marker is field-shaped, so ordinary erased storage and an erased
/// parameter beside it stay avoidable — it does not widen to every line
/// that happens to mention a cause.
#[test]
fn error_cause_slot_is_a_boundary() {
    let slot = "    cause: SmeltUnknown,";
    assert_eq!(
        line_category(slot, false),
        Category::LegitimateBoundary,
        "the ES2022 `cause?: unknown` slot is the canonical source-level unknown"
    );
    let written = "    let mut this: Self = HTTPException { name: String::new(), message: String::new(), stack: None::<String>, cause: SmeltUnknown::Null, status: 0.0 };";
    assert_eq!(
        line_category(written, false),
        Category::LegitimateBoundary,
        "the value written into the cause slot is the same boundary as the slot"
    );
    let storage = "    let causes: Vec<SmeltUnknown> = Vec::new();";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "ordinary erased storage must stay avoidable"
    );
    let parameter = "fn describe(cause_of: SmeltUnknown) -> String {";
    assert_eq!(
        line_category(parameter, false),
        Category::AvoidableErasure,
        "an erased parameter whose name merely contains `cause` must stay avoidable"
    );
    for slot in [
        "    cause: Option<SmeltUnknown>,",
        "    cause: SmeltPresence<SmeltUnknown>,",
    ] {
        assert_eq!(
            line_category(slot, false),
            Category::LegitimateBoundary,
            "the slot of an error that may have no cause is the same slot: {slot}"
        );
    }
    for other in [
        "    cause: Vec<SmeltUnknown>,",
        "    cause: Option<Vec<SmeltUnknown>>,",
        "    cause: SmeltPresence<Vec<SmeltUnknown>>,",
        "    reason: Option<SmeltUnknown>,",
        "    because: Option<SmeltUnknown>,",
        "fn describe(text: JsString, cause: Option<SmeltUnknown>, depth: f64) -> String {",
    ] {
        assert_eq!(
            line_category(other, false),
            Category::AvoidableErasure,
            "only the slot itself, at its whole type, is a boundary: {other}"
        );
    }
}

/// The erased-view write-through setter converts an erased write back to
/// a field's declared type; its erased parameter is that boundary.
#[test]
fn view_write_through_setter_is_a_boundary() {
    assert_eq!(
        line_category(
            "    fn __smelt_set_field(&self, key: &str, value: SmeltUnknown) {",
            false
        ),
        Category::LegitimateBoundary,
        "the setter adapts an erased property write to the field's type"
    );
    assert_eq!(
        line_category("    fn set_label(&self, value: SmeltUnknown) {", false),
        Category::AvoidableErasure,
        "an ordinary erased parameter must stay avoidable"
    );
}

/// The erased-view live getter is the read mirror of the setter: a key
/// chosen at runtime selects one of several differently typed fields.
#[test]
fn live_callable_field_getter_is_a_boundary() {
    assert_eq!(
        line_category(
            "    fn __smelt_get_callable_field(&self, key: &str) -> SmeltUnknown { match key { _ => SmeltUnknown::Undefined } }",
            false
        ),
        Category::LegitimateBoundary,
        "the getter erases one live field on demand for an erased read"
    );
    assert_eq!(
        line_category(
            "    fn get_label(&self, key: &str) -> SmeltUnknown {",
            false
        ),
        Category::AvoidableErasure,
        "an ordinary erased return must stay avoidable"
    );
}

/// `instanceof` a SOURCE class over an erased operand probes the hidden
/// `__smelt_class` marker — runtime narrowing of a value whose static type
/// says nothing (a `catch` binding), so it is a boundary; an erased local
/// holding the same value stays avoidable.
#[test]
fn user_class_instanceof_guard_is_a_boundary() {
    let guard = "    _smelt_tmp_7 = matches!(e.clone().clone(), SmeltUnknown::Object(smelt_value) if matches!(smelt_value.get(\"__smelt_class\"), Some(SmeltUnknown::String(smelt_class_name)) if matches!(&*smelt_class_name, \"UnsupportedPathError\")));";
    assert_eq!(
        line_category(guard, false),
        Category::LegitimateBoundary,
        "a caught source-class error recovers its class from the value's marker"
    );
    let optional = "    let _smelt_tmp_2: bool = matches!(input.clone(), Some(SmeltUnknown::Object(smelt_value)) if matches!(smelt_value.get(\"__smelt_class\"), Some(SmeltUnknown::String(smelt_class_name)) if matches!(&*smelt_class_name, \"Base\" | \"Derived\")));";
    assert_eq!(
        line_category(optional, false),
        Category::LegitimateBoundary,
        "the `Option` receiver spelling of the same guard is the same boundary"
    );
    assert_eq!(
        line_category("    let caught: SmeltUnknown = e;", false),
        Category::AvoidableErasure,
        "an ordinary erased local must stay avoidable"
    );
}

/// `instanceof HostClass` over an erased operand is a boundary.
///
/// The guard reads a `__smelt_*` brand key back off a value whose static
/// type says only "some erased value" — the canonical case being a `catch`
/// binding, which TypeScript types `unknown` by its own rule. That is
/// runtime narrowing, the same edge `tag_check` and `smelt_unknown_is_`
/// name for the primitive tags; the host brands were the one family whose
/// guard was still inlined at the call site.
///
/// The marker is the guard's own shape, so it covers both spellings the
/// emitter produces (plain and `Option` receiver) while an erased local, an
/// erased parameter, and a `contains_key` that is not a `value`-bound brand
/// guard all stay avoidable. A brand probe that is NOT a narrowing guard is
/// not what classifies its line: where the line also carries a boundary
/// adapter (`into_smelt_unknown`), the adapter does, so it is not avoidable.
#[test]
fn host_brand_instanceof_guard_is_a_boundary() {
    let guard = "    _smelt_tmp_3 = matches!(error.clone(), SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"__smelt_domexception\"));";
    assert_eq!(
        line_category(guard, false),
        Category::LegitimateBoundary,
        "a caught host error recovers its class from the value's brand"
    );
    let optional = "    let _smelt_tmp_2: bool = matches!(input.clone(), Some(SmeltUnknown::Object(smelt_value)) if smelt_value.contains_key(\"__smelt_request\"));";
    assert_eq!(
        line_category(optional, false),
        Category::LegitimateBoundary,
        "the `Option` receiver spelling of the same guard is the same boundary"
    );
    let multi = "    _smelt_tmp_4 = matches!(buffer.clone(), SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"__smelt_arraybuffer\") || value.contains_key(\"__smelt_sharedarraybuffer\"));";
    assert_eq!(
        line_category(multi, false),
        Category::LegitimateBoundary,
        "a class with several brands probes each of them in one guard"
    );
    let storage = "    let failure: SmeltUnknown;";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "an ordinary erased local must stay avoidable"
    );
    let parameter = "pub(crate) fn width_of(value: SmeltUnknown) -> f64 {";
    assert_eq!(
        line_category(parameter, false),
        Category::AvoidableErasure,
        "an erased parameter named `value` must stay avoidable"
    );
    let field =
        "    let tag: SmeltUnknown = fields.contains_key(\"__smelt_class\").into_smelt_unknown();";
    assert_ne!(
        line_category(field, false),
        Category::AvoidableErasure,
        "the adapter on this line is what classifies it, not the brand probe"
    );
    let unbranded = "    let seen: Vec<SmeltUnknown> = Vec::from([SmeltUnknown::Bool(entries.contains_key(\"id\"))]);";
    assert_eq!(
        line_category(unbranded, false),
        Category::AvoidableErasure,
        "a `contains_key` that is not a `value`-bound brand guard must stay avoidable"
    );
}

/// `instanceof ErrorClass` over an erased operand is a boundary.
///
/// The sibling of `host_brand_instanceof_guard_is_a_boundary`, and the case
/// a `catch` binding is: the guard reads the thrown value's `__smelt_error`
/// brand slot back to recover its class. TypeScript types a `catch` binding
/// `unknown`, and the exception channel it arrives on carries payloads of
/// unrelated shape on a run-time branch, so no concrete type can stand in.
///
/// The marker is the brand probe itself, so an erased local beside the
/// guard, and an ordinary read of an error record's own `message` field,
/// both stay classified as they were.
#[test]
fn error_brand_instanceof_guard_is_a_boundary() {
    let guard = "    _smelt_tmp_3 = matches!(error.clone(), SmeltUnknown::Object(smelt_value) if matches!(smelt_value.get(\"__smelt_error\"), Some(SmeltUnknown::String(smelt_error_class)) if &*smelt_error_class == \"RangeError\"));";
    assert_eq!(
        line_category(guard, false),
        Category::LegitimateBoundary,
        "a caught error recovers its class from the thrown value's brand"
    );
    let storage = "    let _smelt_tmp_4: SmeltUnknown;";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "an ordinary erased local must stay avoidable"
    );
    let bag = "    let thrown: SmeltRecord<String, SmeltUnknown> = SmeltRecord::new();";
    assert_eq!(
        line_category(bag, false),
        Category::AvoidableErasure,
        "an erased record beside the guard must stay avoidable"
    );
}

/// Erasing a value to hand it to the JSON serializer is a boundary.
///
/// `JSON.stringify`'s output is ECMA-262's, and every one of its rules
/// lives in `Serialize for SmeltUnknown`, so the value crosses at this call
/// and nowhere else. Ordinary erased storage beside it stays avoidable, so
/// the marker does not widen to every line that mentions serde.
#[test]
fn json_serializer_argument_is_a_boundary() {
    let stringify = "    _smelt_tmp_3 = smelt_json_stringify(&SmeltUnknown::Number(4.0 as f64)).expect(\"JSON serialization failed\");";
    assert_eq!(
        line_category(stringify, false),
        Category::LegitimateBoundary,
        "the JSON serializer's argument is the JSON value boundary"
    );
    let storage = "    let payloads: Vec<SmeltUnknown> = Vec::new();";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "ordinary erased storage must stay avoidable"
    );
    let parse =
        "    let parsed: SmeltUnknown = serde_json::from_str(text).unwrap_or(SmeltUnknown::Null);";
    assert_eq!(
        line_category(parse, false),
        Category::AvoidableErasure,
        "the marker is the stringify argument, not every serde call"
    );
}

/// A class's erased prototype slot is a boundary.
///
/// The class itself stays concrete — this is only the adapter that lets an
/// already-erased instance answer a method looked up by string name. An
/// ordinary erased local is unaffected, so the marker does not widen past
/// the slot.
#[test]
fn erased_class_prototype_slot_is_a_boundary() {
    for line in [
        "    fn __smelt_proto_entries(&self) -> Vec<(String, SmeltUnknown)> {",
        "        let mut smelt_proto_entries: Vec<(String, SmeltUnknown)> = Vec::new();",
        "        smelt_object_entries.extend(smelt_struct_value.__smelt_proto_entries());",
        "    pub(crate) fn __smelt_prototype_methods() -> Vec<(String, SmeltUnknown)> {",
        "    fn __smelt_own_methods(&self) -> Vec<(Option<&'static str>, String, SmeltUnknown)> {",
    ] {
        assert_eq!(
            line_category(line, false),
            Category::LegitimateBoundary,
            "a method reached by runtime name on an erased instance has no \
             concrete, union, or generic spelling: {line}"
        );
    }
    assert_eq!(
        line_category(
            "    let entries: Vec<(String, SmeltUnknown)> = Vec::new();",
            false
        ),
        Category::AvoidableErasure,
        "an ordinary erased entry list is not the prototype slot"
    );
}

#[test]
fn erased_typeof_call_is_a_boundary() {
    // `typeof` on an erased value asks for that value's runtime tag. The
    // inlined nine-arm `match` this call replaced was already classified as
    // a boundary (its `SmeltUnknown::Function` arm matched), so the helper
    // call must classify the same way -- otherwise factoring an identical
    // table out of 20-odd sites would read as an erasure regression.
    let call = "    _smelt_tmp_11 = smelt_typeof(&a).to_owned();";
    assert_eq!(
        line_category(call, false),
        Category::LegitimateBoundary,
        "reading an erased value's runtime tag is runtime narrowing"
    );
    // The residual erased value on a line that ALSO calls `smelt_typeof` is
    // covered by the same boundary, exactly as it was when the tag match was
    // spelled out inline on that line.
    let nested = "    _smelt_tmp_4 = smelt_typeof(&(match nested.clone() { SmeltUnknown::Object(map) => smelt_get_object_field(&map, \"k\"), _ => SmeltUnknown::Undefined })).to_owned();";
    assert_eq!(
        line_category(nested, false),
        Category::LegitimateBoundary,
        "the tag read covers the erased operand it narrows"
    );
    // A concrete union's `typeof` never mentions `SmeltUnknown`, so it is
    // not counted at all; ordinary erased storage stays avoidable.
    let storage = "    let tag: SmeltUnknown = value.clone();";
    assert_eq!(
        line_category(storage, false),
        Category::AvoidableErasure,
        "ordinary erased storage must stay avoidable"
    );
}

#[test]
fn erased_function_call_is_a_boundary() {
    // The function made for a typed one, in place and by the helper.
    let forward = "::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| Ok((smelt_callback)()))";
    let in_place = format!("    kept = SmeltUnknown::Function({forward});");
    let call =
        format!("    kept = {{ smelt_erase_function(&smelt_source_fn, |_| (), || {forward}) }};");
    for line in [in_place.as_str(), call.as_str()] {
        assert_eq!(
            line_category(line, false),
            Category::LegitimateBoundary,
            "a function crosses to untyped code: {line}"
        );
    }
    // The crossing covers its own statement only.
    let beside = "    smelt_erase_function(&f, |_| (), || g); let kept: SmeltUnknown = b.clone();";
    assert_eq!(
        classify_occurrences(beside, false),
        vec![Category::AvoidableErasure],
        "erased storage beside a crossing must stay avoidable"
    );
}

#[test]
fn erased_number_conversion_call_is_a_boundary() {
    // One operand, converted by the inline table and by the helper that also
    // asks an object for its primitive: the report counts both alike.
    let operand = "(match a.clone() { SmeltUnknown::Array(v) => SmeltUnknown::Number(v.len() as f64), other => other })";
    let table = format!(
        "    small = i < (match {operand} {{ SmeltUnknown::Number(n) => n, SmeltUnknown::Bool(b) => f64::from(b), SmeltUnknown::Function(_) | SmeltUnknown::Promise(_) => f64::NAN }});"
    );
    let call = format!("    small = i < (smelt_unknown_to_number(&{operand}));");
    for line in [table.as_str(), call.as_str()] {
        assert_eq!(
            line_category(line, false),
            Category::LegitimateBoundary,
            "the conversion reads the runtime tag of its operand: {line}"
        );
    }
    // The conversion covers its own statement only.
    let beside =
        "    let n: f64 = smelt_unknown_to_number(&a); let kept: SmeltUnknown = b.clone();";
    assert_eq!(
        classify_occurrences(beside, false),
        vec![Category::AvoidableErasure],
        "erased storage beside a conversion must stay avoidable"
    );
}

#[test]
fn erased_read_calls_are_a_boundary() {
    let read = "    let d: SmeltRecord<JsString, f64> = smelt_untyped_dictionary(v.into_smelt_unknown(), |smelt_value: SmeltUnknown| smelt_untyped_number(&smelt_value), smelt_converted_entries);";
    assert_eq!(
        line_category(read, false),
        Category::LegitimateBoundary,
        "the conversion of an item belongs to the read"
    );
    // A read covers its own statement only, and a field's getter is no read.
    for beside in [
        "    let n: f64 = smelt_untyped_number(&a); let kept: SmeltUnknown = b.clone();",
        "    let items: SmeltList<SmeltUnknown> = this.smelt_read_items();",
    ] {
        assert_eq!(
            classify_occurrences(beside, false),
            vec![Category::AvoidableErasure],
            "{beside}"
        );
    }
}

#[test]
fn claimed_read_is_a_boundary() {
    let check = r#"match pipe(text, steps) { SmeltUnknown::String(v) => v, other => smelt_refuse_claim("string", &other) };"#;
    let line = format!("    word = {check}");
    assert_eq!(
        line_category(&line, false),
        Category::LegitimateBoundary,
        "the read checks the runtime tag of what was answered"
    );
    // The check covers its own statement only: the answer held first, or beside it.
    let held = "    let answer: SmeltUnknown = pipe(text, steps);";
    assert_eq!(line_category(held, false), Category::AvoidableErasure);
    let beside = format!("{line} let kept: SmeltUnknown = b.clone();");
    assert_eq!(
        classify_occurrences(&beside, false).last(),
        Some(&Category::AvoidableErasure),
        "erased storage beside a check must stay avoidable"
    );
}

#[test]
fn this_receiver_channel_is_a_boundary() {
    // One erased callable reached through two structurally unrelated
    // receivers. `capped` is created once, with one fixed Rust signature,
    // and is then invoked as a method of two objects that share no field.
    // Whatever type the receiver read could have been given at creation
    // time would be wrong for at least one of these calls, so no concrete
    // struct, generated union arm, or scoped generic can represent it --
    // only the dynamic channel can, and the value is recovered by narrowing
    // the tag.
    for line in [
        "    let _smelt_tmp_1: SmeltUnknown = smelt_this();",
        "    let _smelt_tmp_2: SmeltUnknown = smelt_frame_this.clone();",
        "    let _smelt_tmp_4 = capped.smelt_bind_this(SmeltUnknown::Object(left.clone()));",
        "    let _smelt_tmp_5 = capped.smelt_bind_this(SmeltUnknown::Object(right.clone()));",
        "        let _smelt_this_guard = smelt_push_this(receiver.clone());",
    ] {
        assert_eq!(
            line_category(line, false),
            Category::LegitimateBoundary,
            "the `this` receiver is supplied by the call site, not by any \
             statically known type: {line}"
        );
    }
    // Storing an ordinary program value as `SmeltUnknown` is still
    // avoidable erasure -- the marker must not widen past the channel.
    assert_eq!(
        line_category(
            "    let total: SmeltUnknown = SmeltUnknown::Number(1.0);",
            false
        ),
        Category::AvoidableErasure,
        "an ordinary erased local is not the `this` channel"
    );
}

/// The panic-recovery exception payload is a dynamic boundary, and the
/// marker does not swallow ordinary error-record construction.
///
/// A `catch` binding has no static type — TypeScript types it `unknown` —
/// and the payload is rebuilt from a recovered panic message, so no concrete
/// struct, generated union arm, or scoped generic can represent it: the
/// branch that produced the panic is only known at run time. Only the
/// recovery site's `__smelt_error` *message binding* is matched, so an
/// `Error` record built from program values keeps whatever classification it
/// had.
#[test]
fn panic_recovery_payload_is_a_boundary() {
    let recovery = "            let e = SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"__smelt_error\".to_owned(), SmeltUnknown::String(\"Error\".into())), (\"message\".to_owned(), SmeltUnknown::String(__smelt_error.into()))])));";
    assert_eq!(
        line_category(recovery, false),
        Category::LegitimateBoundary,
        "the recovered panic payload is the exception ABI, not program storage"
    );
    // The same record shape built from a program value (a source
    // `new Error(message)`) is NOT reclassified by this marker.
    let program_error = "            let e = SmeltUnknown::Object(SmeltObject::new(Vec::from([(\"__smelt_error\".to_owned(), SmeltUnknown::String(\"Error\".into())), (\"message\".to_owned(), SmeltUnknown::String(message.clone().into()))])));";
    assert_eq!(
        line_category(program_error, false),
        Category::AvoidableErasure,
        "an Error record built from program values keeps its classification"
    );
}

/// The inverse direction of the same boundary: a stored property key handed
/// back to the program as a symbol VALUE.
///
/// `Object.getOwnPropertySymbols` / `Reflect.ownKeys` / erased-Map
/// enumeration produce symbols, and round 10 moved that conversion behind
/// one prelude helper so the frontend and the runtime derive a symbol's key
/// the same way. The `SmeltUnknown::Symbol` tag therefore sits inside the
/// helper rather than at the call site, so the call site carries its own
/// marker and keeps the classification the inline spelling had.
#[test]
fn symbol_key_inverse_is_a_boundary() {
    let own_symbols = "    let keys: SmeltList<SmeltUnknown> = Into::<SmeltList<_>>::into(record.keys().filter_map(|key| smelt_own_symbol_key_value(&key)).collect::<Vec<_>>());";
    assert_eq!(
        line_category(own_symbols, false),
        Category::LegitimateBoundary,
        "recovering a symbol value from its key is the same boundary as minting one"
    );
    // A list of erased values built any other way keeps its classification:
    // the marker names one helper, not "a list of SmeltUnknown".
    let plain_list = "    let keys: SmeltList<SmeltUnknown> = Into::<SmeltList<_>>::into(record.keys().map(|key| SmeltUnknown::String(key.into())).collect::<Vec<_>>());";
    assert_eq!(
        line_category(plain_list, false),
        Category::AvoidableErasure,
        "a string-keyed projection is still avoidable erasure"
    );
}

/// The hoisted erased-record-to-class conversion keeps the boundary
/// classification its inline spelling had.
#[test]
fn record_conversion_helper_is_a_boundary() {
    let signature = "fn __smelt_from_unknown_record_0(smelt_value: SmeltUnknown) -> Context {";
    assert_eq!(
        line_category(signature, false),
        Category::LegitimateBoundary,
        "the helper is the erased-to-class adapter that used to be inlined"
    );
    let inline = "    _smelt_tmp_10 = match (err).into_smelt_unknown() { SmeltUnknown::Object(values) => { let smelt_record_map = values.smelt_shared_record(); }, _ => Default::default() };";
    assert_eq!(
        line_category(inline, false),
        Category::LegitimateBoundary,
        "the inline spelling it replaces was a boundary"
    );
    let ordinary = "fn helper(value: SmeltUnknown) -> Context {";
    assert_eq!(
        line_category(ordinary, false),
        Category::AvoidableErasure,
        "an ordinary function taking SmeltUnknown is still avoidable erasure"
    );
}

/// An untyped `JSON.parse` result is a run-time JSON value.
#[test]
fn untyped_json_parse_is_a_boundary() {
    let line = r#"    let _smelt_tmp_14: SmeltUnknown = smelt_json_parse(&"{\"maxAge\": 12.7}".to_owned())?;"#;
    assert_eq!(
        line_category(line, false),
        Category::LegitimateBoundary,
        "a parsed JSON document's shape exists only at run time"
    );
    // One parse yields different SHAPES from different texts; no concrete
    // type, union arm or scoped generic chosen at compile time can hold
    // `null`, `3` and `{..}` from the same call site except the erased
    // carrier (runtime fixture `json_parse_any_value` runs all of them).
    let typed = "    let _smelt_tmp_3: SmeltRecord<String, SmeltUnknown> = Default::default();";
    assert_eq!(line_category(typed, false), Category::AvoidableErasure);
}

/// A `node:sqlite` row read is a run-time document, like an untyped
/// `JSON.parse`; its parameters are not.
#[test]
fn sqlite_row_read_is_a_boundary() {
    let all = "    let _smelt_tmp_4: SmeltList<SmeltUnknown> = statement.smelt_sqlite_all(&[])?;";
    let get = "    let _smelt_tmp_5: SmeltUnknown = statement.smelt_sqlite_get(&[&id])?;";
    for line in [all, get] {
        assert_eq!(
            line_category(line, false),
            Category::LegitimateBoundary,
            "a row's columns are chosen by the SQL text at run time: {line}"
        );
    }
    // One statement yields different column sets from the same call site
    // when the schema it reads changes under it (`SELECT *` after an
    // `ALTER TABLE ... ADD COLUMN`); no struct, union arm or scoped generic
    // fixed at compile time holds both (runtime fixture
    // `node_sqlite_database` reads rows with INTEGER, REAL, TEXT and NULL
    // columns from one statement). A parameter erased by hand is NOT
    // covered: parameters bind at their own types.
    let erased_parameter = "    let changes = statement.run(&[&SmeltUnknown::Number(id as f64)])?;";
    assert_eq!(
        line_category(erased_parameter, false),
        Category::AvoidableErasure
    );
}

/// An optional erased value read at the erased carrier is an adapter between
/// two erased spellings, not new erasure.
#[test]
fn optional_unknown_read_is_a_boundary() {
    let line = "    _smelt_tmp_3 = smelt_optional_unknown_or_undefined(value.clone());";
    assert_eq!(
        line_category(line, false),
        Category::LegitimateBoundary,
        "an optional erased value read at the erased carrier adds no erasure"
    );
    assert!(line.contains(smelt_codegen_rust::OPTIONAL_UNKNOWN_OR_UNDEFINED_FN));
    // Spelling the same absence by hand is not a marker: only the named
    // adapter, whose input is already erased, is classified as a boundary.
    let by_hand = "    _smelt_tmp_3 = value.clone().unwrap_or(SmeltUnknown::Undefined);";
    assert_eq!(line_category(by_hand, false), Category::AvoidableErasure);
}

/// An erased `T | null | undefined` read at the erased carrier is the same
/// boundary adapter as [`optional_unknown_read_is_a_boundary`]: the payload is
/// `SmeltUnknown` on both sides, and no concrete type, union or generic can
/// hold the value instead (the type parameter already renders erased, which
/// is what made the read land on the carrier).
#[test]
fn nullish_unknown_read_is_a_boundary() {
    let line = "    _smelt_tmp_3 = smelt_nullish_unknown_or_undefined(object.clone());";
    assert_eq!(
        line_category(line, false),
        Category::LegitimateBoundary,
        "an erased two-absence value read at the erased carrier adds no erasure"
    );
    assert!(line.contains(smelt_codegen_rust::NULLISH_UNKNOWN_OR_UNDEFINED_FN));
    let by_hand = "    _smelt_tmp_3 = object.clone().map_or(SmeltUnknown::Undefined, |smelt_value| smelt_value.clone().map_or(SmeltUnknown::Null, |smelt_value| smelt_value));";
    assert_eq!(line_category(by_hand, false), Category::AvoidableErasure);
}

/// A widened class's conversion between two of its instantiations is a
/// boundary; the same erasure written for a program value is not.
///
/// Regression for `smelt_codegen_rust::WIDENED_VIEW_MARKERS`: a
/// `Parser<number>` read as a `Parser<unknown>` keeps its `ParserInner<f64>`
/// record, and the view converts a field typed by `V` through the erased
/// carrier, because no concrete type, generated union or scoped generic can
/// name the field at the arguments the object was built with
/// (`upcast_view_cli_tests`).
#[test]
fn widened_view_conversion_is_a_boundary() {
    for line in [
        "    fn smelt_extract_field_items(smelt_value: SmeltUnknown) -> SmeltList<V> { SmeltFromUnknown::smelt_from_unknown(smelt_value) }",
        "    fn smelt_erase_field_last(smelt_value: &Option<V>) -> SmeltUnknown { smelt_value.clone().map_or(SmeltUnknown::Null, |smelt_value| (smelt_value).into_smelt_unknown()) }",
        "trait ParserSmeltView<V: 'static> { fn smelt_identity(&self) -> *const (); fn smelt_root(&self) -> ::std::rc::Rc<dyn ::std::any::Any>; fn smelt_erase(&self) -> SmeltUnknown; }",
        "    fn smelt_may_view() -> bool { let smelt_self = ::std::any::TypeId::of::<Self>(); let _ = smelt_self; smelt_self == ::std::any::TypeId::of::<Parser<SmeltUnknown>>() }",
    ] {
        // These items sit after the prelude marker (program code by
        // provenance), so only a boundary marker keeps them out of the
        // avoidable count.
        assert_eq!(
            program_line_category(line),
            Category::LegitimateBoundary,
            "a widened view conversion adds no erasure: {line}"
        );
    }
    let by_hand = "    fn extract_items(smelt_value: SmeltUnknown) -> SmeltList<V> { SmeltFromUnknown::smelt_from_unknown(smelt_value) }";
    assert_eq!(program_line_category(by_hand), Category::AvoidableErasure);
}

/// An erased generic array handed to another erased slot is a boundary
/// adapter; the general list conversion and a source `unknown[]` wrap are
/// not.
///
/// The lines are the generated spellings of the two alias helpers
/// (`smelt_codegen_rust::erased_list_alias`). Before #250 the same
/// conversions rebuilt the array through `into_smelt_unknown`, which this
/// classifier already counted as a boundary; the helper names keep that
/// classification for the aliasing spelling.
#[test]
fn erased_generic_list_alias_is_a_boundary() {
    let list_alias = "            let _smelt_tmp_3: SmeltList<SmeltUnknown> = smelt_alias_erased_generic_list(items.clone());";
    assert_eq!(
        line_category(list_alias, false),
        Category::LegitimateBoundary,
        "an erased generic list handed to an erased-list slot adds no erasure"
    );
    let array_alias = "    _smelt_tmp_4 = !(SmeltUnknown::Array(smelt_alias_erased_generic_array(a.clone())) == SmeltUnknown::Array(smelt_alias_erased_generic_array(b.clone())));";
    assert_eq!(
        line_category(array_alias, false),
        Category::LegitimateBoundary,
        "an erased generic list wrapped as an `unknown` array adds no erasure"
    );
    // The names are the codegen crate's own constants, so a rename on that
    // side cannot silently drop the classification.
    assert!(list_alias.contains(smelt_codegen_rust::ERASED_GENERIC_LIST_ALIAS_FN));
    assert!(array_alias.contains(smelt_codegen_rust::ERASED_GENERIC_ARRAY_ALIAS_FN));
    // The general list conversion is not a marker, and neither is the
    // direct wrap a source `unknown[]` keeps: both stay avoidable.
    let general = "            let _smelt_tmp_3: SmeltList<SmeltUnknown> = Into::<SmeltList<_>>::into(items.clone());";
    assert_eq!(
        line_category(general, false),
        Category::AvoidableErasure,
        "the general list conversion must not hide erasure"
    );
    let source_unknown = "    _smelt_tmp_4 = !(SmeltUnknown::Array(a.clone().into()) == SmeltUnknown::Array(b.clone().into()));";
    assert_eq!(
        line_category(source_unknown, false),
        Category::AvoidableErasure,
        "a source `unknown[]` wrap keeps its avoidable classification"
    );
}

/// A JavaScript symbol VALUE has no static counterpart; its use as a member
/// KEY has one and must stay unaffected.
/// A `finally`'s pending thrown value is the exception payload: any
/// JavaScript value, held only between the handler and the rethrow. An
/// ordinary erased temporary next to it stays avoidable.
#[test]
fn pending_thrown_value_is_a_boundary() {
    for line in [
        "    let mut smelt_pending_thrown: SmeltUnknown;",
        "    smelt_pending_thrown = SmeltUnknown::Undefined;",
        "    let mut smelt_pending_thrown_1: SmeltUnknown;",
    ] {
        assert_eq!(
            line_category(line, false),
            Category::LegitimateBoundary,
            "{line}"
        );
    }
    assert_eq!(
        line_category("    let _smelt_tmp_4: SmeltUnknown;", false),
        Category::AvoidableErasure
    );
}

/// The value a `yield` evaluates to is what the consumer sent; it is erased only
/// when the source declares the generator's `TNext` `unknown`, which any value
/// satisfies. A plain erased temporary stays avoidable.
#[test]
fn generator_resume_is_a_boundary() {
    let resume = "    let _smelt_tmp_1: SmeltUnknown = { smelt_co.yield_(_smelt_tmp_0).await; let smelt_command = smelt_generator_input.borrow_mut().take().unwrap_or_else(|| SmeltGeneratorCommand::Next(Default::default())); match smelt_command { SmeltGeneratorCommand::Next(smelt_value) => smelt_value, SmeltGeneratorCommand::Return(smelt_value) => return smelt_value, SmeltGeneratorCommand::Throw(smelt_error) => smelt_panic_throw(smelt_error) } };";
    assert_eq!(line_category(resume, false), Category::LegitimateBoundary);
    assert_eq!(
        line_category(
            "    let _smelt_tmp_1: SmeltUnknown = _smelt_tmp_0.clone();",
            false
        ),
        Category::AvoidableErasure
    );
}

#[test]
fn symbol_value_is_a_boundary() {
    let symbol_value =
        "    let key: SmeltUnknown = SmeltUnknown::Symbol(\"Symbol()@21\".to_owned().into());";
    assert_eq!(
        line_category(symbol_value, false),
        Category::LegitimateBoundary,
        "a symbol's identity is a run-time property with no static carrier"
    );
    // The KEY side is static and carries no erasure at all: a module-level
    // `const K = Symbol()` folds to a synthetic member name and the read is
    // an ordinary field access. Nothing here should reclassify a line that
    // merely mentions the folded name.
    let member_read = "    let value: f64 = holder.__smelt_get___smelt_symbol_unique_symbol_21();";
    assert_eq!(
        count_value_erasures(member_read),
        0,
        "a symbol-keyed member read is not an erasure site at all"
    );
}

/// The global object and the in-place `Object.assign` onto it are
/// boundaries: the members exist only because some earlier statement (or
/// the host) put them there, so a read's shape is a run-time fact.
///
/// The contrast lines stay avoidable: an erased LOCAL declared next to the
/// global object, and a typed record merge, carry no boundary marker.
#[test]
fn global_object_members_are_run_time_facts() {
    let read = "    let manifest: SmeltUnknown = smelt_get_unknown_field(&smelt_global_object(), \"__MANIFEST\").clone();";
    assert_eq!(line_category(read, false), Category::LegitimateBoundary);
    let write = "    let _smelt_tmp_3: SmeltUnknown = { let mut smelt_target = smelt_global_object(); smelt_unknown_assign(&mut smelt_target, &SmeltUnknown::Object(SmeltObject::new(Vec::new()))); smelt_target };";
    assert_eq!(line_category(write, false), Category::LegitimateBoundary);
    let helper = "fn smelt_global_object() -> SmeltUnknown { thread_local! { static SMELT_GLOBAL_OBJECT: SmeltObject = SmeltObject::new(Vec::new()); } SmeltUnknown::Object(SMELT_GLOBAL_OBJECT.with(Clone::clone)) }";
    assert_eq!(line_category(helper, false), Category::RuntimePrelude);
    let erased_local = "    let mut _smelt_tmp_4: SmeltUnknown;";
    assert_eq!(
        line_category(erased_local, false),
        Category::AvoidableErasure
    );
}

/// An erased callable (`SmeltErasedFunction`) narrowed into a typed slot is
/// a boundary: es-toolkit's `iterateeToolkit(..) as (value: any) => any`
/// reaches `countBy`'s typed `mapper` slot with its own types already
/// erased, so the adapter can only forward the slot's arguments into the
/// erased vector. A typed source keeps the typed adapter, which binds
/// `smelt_adapted` instead and stays avoidable when it erases.
#[test]
fn erased_callable_narrowing_is_a_boundary() {
    let narrowed = "    _smelt_tmp_20 = { let smelt_identity_source = (_smelt_tmp_19).callback.clone(); let smelt_narrowed_callable = ::std::rc::Rc::new({ let _smelt_adapted_callback = _smelt_tmp_19.clone(); move |smelt_arg0: &SmeltUnknown| _smelt_adapted_callback.call({ let mut smelt_forwarded_args = Vec::new(); smelt_forwarded_args.push(smelt_arg0.clone()); Into::<SmeltList<_>>::into(smelt_forwarded_args) }) }); smelt_link_function_identity(&smelt_narrowed_callable, &smelt_identity_source); smelt_narrowed_callable };";
    assert_eq!(
        line_category(narrowed, false),
        Category::LegitimateBoundary,
        "the erased callable's own types are gone before the slot sees it"
    );
    let typed = "    let f = { let smelt_identity_source = g.clone(); let smelt_adapted = ::std::rc::Rc::new({ let _smelt_adapted_callback = g.clone(); move |smelt_arg0: &SmeltUnknown| (_smelt_adapted_callback)(smelt_arg0) }); smelt_link_function_identity(&smelt_adapted, &smelt_identity_source); smelt_adapted };";
    assert_eq!(
        line_category(typed, false),
        Category::AvoidableErasure,
        "a typed source's adapter erasing its parameter is still avoidable"
    );
}

/// An erased callable built as its carrier struct is the boundary
/// `SmeltUnknown::Function` is, while a slot DECLARED as the carrier is
/// avoidable storage: es-toolkit's `let capped: SmeltErasedFunction;` holds
/// the result of an `any`-typed callee a typed signature could carry.
#[test]
fn erased_function_construction_is_a_boundary() {
    let built = "    let _smelt_tmp_3 = { let smelt_value = SmeltErasedFunction { callback: { let smelt_callback = ::std::rc::Rc::new(|x: f64| x); ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| smelt_args[0].clone()) }, length: 1.0, object: None }; smelt_value };";
    assert_eq!(line_category(built, false), Category::LegitimateBoundary);
    let stored = "    let capped: SmeltErasedFunction;";
    assert_eq!(line_category(stored, false), Category::AvoidableErasure);
    assert_eq!(count_value_erasures(stored), 1);
    // The overloaded callable-object slot keeps its existing boundary rule
    // (`erased_callable_object_slot_is_a_boundary`): counting the carrier
    // does not reclassify it.
    let field = "    __smelt_call: SmeltErasedFunction,";
    assert_eq!(line_category(field, false), Category::LegitimateBoundary);
}

/// Counting finds every erased token on a line, in order, both spellings.
#[test]
fn counts_occurrences_per_line() {
    assert_eq!(count_value_erasures("SmeltUnknown SmeltUnknown"), 2);
    assert_eq!(count_value_erasures("nothing here"), 0);
    assert_eq!(
        erased_token_spans("f(a: SmeltErasedFunction, b: SmeltUnknown)"),
        vec![5..24, 29..41]
    );
}

/// Fallibility-wrapping annotation tokens are excluded from the value count.
#[test]
fn count_value_erasures_excludes_annotation_spellings() {
    // The `Ok::<...>` turbofish annotates the Result Ok arm; wrapping a bare
    // return value in it must not raise the erased-value count.
    assert_eq!(
        count_value_erasures("        Ok::<SmeltUnknown, Box<dyn std::error::Error>>(value)"),
        count_value_erasures("        value"),
        "the Ok turbofish adds no erased value versus the unwrapped return"
    );
    // A genuine erased value inside the Ok turbofish is still counted once.
    assert_eq!(
        count_value_erasures(
            "        Ok::<SmeltUnknown, Box<dyn std::error::Error>>(SmeltUnknown::Undefined)"
        ),
        1
    );

    // A closure signature made fallible must not inflate: its
    // `Result<SmeltUnknown, ..>` return annotation counts nothing.
    //
    // Old requirement: it counted the same as the erased-carrier spelling
    // `let cb: SmeltErasedFunction = f;`, i.e. zero, because the scan counted
    // `SmeltUnknown` tokens only. New requirement (2026-11, method change in
    // `blocker-logs/smelt-unknown-report.md`): an erased callable is an
    // erased value and counts once, so the comparison is against zero. The
    // guarantee the assertion protects, that fallibility wrapping is
    // count-neutral, is unchanged.
    assert_eq!(
        count_value_erasures(
            "    let cb: Rc<dyn Fn(SmeltList<i64>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = f;"
        ),
        0,
        "a fallible closure return annotation must be count-neutral"
    );
    assert_eq!(
        count_value_erasures("    let cb: SmeltErasedFunction = f;"),
        1,
        "an erased callable is one erased value"
    );

    // A bare `-> SmeltUnknown` return still counts its value.
    assert_eq!(count_value_erasures("fn f() -> SmeltUnknown {"), 1);
}

/// Prelude definition starts and single-line helpers toggle state correctly.
#[test]
fn tracks_prelude_helper_regions() {
    let mut in_prelude = false;
    update_prelude_helper_state("pub enum SmeltUnknown {", &mut in_prelude);
    assert!(in_prelude, "enum def opens a prelude region");
    update_prelude_helper_state("    Number(f64),", &mut in_prelude);
    assert!(in_prelude, "field lines stay inside the region");
    update_prelude_helper_state("}", &mut in_prelude);
    assert!(!in_prelude, "left-margin close ends the region");

    // A one-line helper opens and closes on the same line.
    update_prelude_helper_state(
        "fn smelt_missing() -> SmeltUnknown { SmeltUnknown::Undefined }",
        &mut in_prelude,
    );
    assert!(!in_prelude, "one-line helper does not leak state");
}

/// The enum definition and helper bodies classify as runtime prelude.
#[test]
fn classifies_runtime_prelude() {
    assert_eq!(
        line_category("pub enum SmeltUnknown {", false),
        Category::RuntimePrelude
    );
    assert_eq!(
        line_category("    SmeltUnknown::Number(*value)", true),
        Category::RuntimePrelude,
        "inside a helper body everything is prelude"
    );
}

/// Erased callables, promises, and adapters are legitimate boundaries.
#[test]
fn classifies_legitimate_boundaries() {
    assert_eq!(
        line_category("let f = SmeltUnknown::Function(rc);", false),
        Category::LegitimateBoundary
    );
    assert_eq!(
        line_category("SmeltUnknown::Promise(promise)", false),
        Category::LegitimateBoundary
    );
    assert_eq!(
        line_category("value.into_smelt_unknown()", false),
        Category::LegitimateBoundary
    );
}

/// The live erasure of a typed `Map`/`Set` is the same boundary as the
/// snapshot adapter it replaces at the same site, so it does not count as
/// avoidable erasure.
#[test]
fn live_container_erasure_is_a_boundary() {
    assert_eq!(
        line_category(
            "    let _smelt_tmp_3: SmeltUnknown = map.clone().into_live_smelt_unknown();",
            false
        ),
        Category::LegitimateBoundary
    );
}

#[test]
fn shared_type_param_erasure_is_a_boundary() {
    assert_eq!(
        line_category(
            "    let smelt_push_item = (value.clone()).smelt_into_shared_unknown();",
            false
        ),
        Category::LegitimateBoundary
    );
}

/// Program storage and signatures classify as avoidable erasure.
#[test]
fn classifies_avoidable_erasure() {
    assert_eq!(
        line_category("fn my_program_fn(x: SmeltUnknown) -> SmeltUnknown {", false),
        Category::AvoidableErasure
    );
    assert_eq!(
        line_category("let values: Vec<SmeltUnknown> = Vec::new();", false),
        Category::AvoidableErasure
    );
}

/// A `__smelt_update_tmp` snapshot whose type is `SmeltUnknown` only because
/// its update target is an already-erased dynamic value (e.g. an erased
/// `unknown` callback parameter in `(v) => v++`) is a boundary adapter, not
/// avoidable program storage: no concrete type can represent it because the
/// underlying target is erased. Array-padding index uses that merely
/// reference the temp stay avoidable.
#[test]
fn classifies_update_snapshot_at_erased_target_as_boundary() {
    assert_eq!(
        line_category(
            "    let __smelt_update_tmp: SmeltUnknown = _smelt_tmp_2.clone();",
            false
        ),
        Category::LegitimateBoundary
    );
    assert_eq!(
        line_category(
            "    let __smelt_update_tmp_1: SmeltUnknown = closure_arg_0.clone();",
            false
        ),
        Category::LegitimateBoundary
    );
    // Referencing the temp as an array index is not the boundary: array
    // padding with `SmeltUnknown::Null`/`Undefined` remains avoidable.
    assert_eq!(
        line_category(
            "    arr.resize(smelt_assign_index, SmeltUnknown::Null); let i = __smelt_update_tmp.clone();",
            false
        ),
        Category::AvoidableErasure
    );
}

/// Normalization collapses literals and digits but keeps identifiers.
#[test]
fn normalize_collapses_literals_keeps_identifiers() {
    assert_eq!(
        normalize_line("    let x: Vec<SmeltUnknown> = vec![42, 7];"),
        "let x: Vec<SmeltUnknown> = vec![N, N];"
    );
    assert_eq!(
        normalize_line("SmeltUnknown::String(\"hello\".to_owned())"),
        "SmeltUnknown::String(\"S\".to_owned())"
    );
}

/// Whether each line of `text` reads as inside a generated adapter.
fn adapter_lines(text: &str) -> Vec<bool> {
    let mut adapter = AdapterBody::default();
    text.lines().map(|line| adapter.advance(line)).collect()
}

/// Adapter bodies are boundary code, and the rule stops at their closing
/// brace: a program type has no concrete form for `SmeltUnknown::Object`,
/// because producing the erased object is what the adapter is for.
#[test]
fn adapter_bodies_are_boundary_and_end_at_their_brace() {
    let text = "impl IntoSmeltUnknown for Route {\n    fn into_smelt_unknown(self) -> SmeltUnknown {\n        SmeltUnknown::Object(object)\n    }\n}\nfn program() -> SmeltUnknown {\n}\n";
    assert_eq!(
        adapter_lines(text),
        [true, true, true, true, true, false, false]
    );
}

/// A live record's `SmeltLiveObject` impl is its erasure, property by
/// property: an adapter. The record's struct, whose fields are typed, and a
/// program function after it stay judged.
#[test]
fn live_object_impl_is_an_adapter() {
    let text = "struct PointInner {\n    extra: SmeltUnknown,\n}\nimpl SmeltLiveObject for Point {\n    fn smelt_field_get(&self, key: JsStr<'_>) -> Option<SmeltUnknown> {\n        None\n    }\n}\nfn program() -> SmeltUnknown {\n}\n";
    assert_eq!(
        adapter_lines(text),
        [
            false, false, false, true, true, true, true, true, false, false
        ]
    );
}

/// Program methods beside `from_smelt_unknown` in one `impl` stay judged,
/// so erasure in them still counts as avoidable.
#[test]
fn program_methods_beside_an_adapter_method_stay_avoidable() {
    let text = "impl Route {\n    fn from_smelt_unknown(value: SmeltUnknown) -> Self {\n        Self::default()\n    }\n    fn path(&self) -> SmeltUnknown {\n        SmeltUnknown::Null\n    }\n}\n";
    assert_eq!(
        adapter_lines(text),
        [false, true, true, true, false, false, false, false]
    );
}

/// A polymorphic class's erasure body moved into an inherent method
/// (`codegen::class_polymorphism`) is adapter code; the program method beside
/// it is not.
#[test]
fn moved_erasure_methods_are_adapters() {
    let text = "impl Shape {\n    fn __smelt_project_into_smelt_unknown(self) -> SmeltUnknown {\n        let mut __smelt_entries: Vec<(String, SmeltUnknown)> = Vec::new();\n    }\n    fn __smelt_own_into_smelt_unknown(self) -> SmeltUnknown { SmeltUnknown::Null }\n    fn area(&self) -> SmeltUnknown {\n        SmeltUnknown::Null\n    }\n}\n";
    assert_eq!(
        adapter_lines(text),
        [false, true, true, true, true, false, false, false, false]
    );
}

/// Naming the trait in a bound does not make an item an adapter.
#[test]
fn a_generic_bound_is_not_an_adapter() {
    let text = "impl<T: Clone + IntoSmeltUnknown + SmeltFromUnknown> Default for Cell<T> {\n    fn default() -> Self {\n    }\n}\n";
    assert_eq!(adapter_lines(text), [false, false, false, false]);
}

/// Record recovery and JSON decoders are adapters; a one-line item closes
/// on its own line rather than swallowing what follows.
#[test]
fn decoders_are_adapters_and_one_liners_close_themselves() {
    let text = "fn smelt_decode_6(value: &SmeltUnknown) -> bool { true }\nfn program(value: SmeltUnknown) {\n}\nfn __smelt_from_unknown_record_1(smelt_value: SmeltUnknown) -> Raw {\n    decode(smelt_value)\n}\n";
    assert_eq!(adapter_lines(text), [true, false, false, true, true, true]);
}

/// A full scan groups by shape, tallies categories, and stays deterministic.
#[test]
fn scan_groups_and_categorizes() {
    let dir =
        std::env::temp_dir().join(format!("smelt-unknown-report-test-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("gen.rs");
    std::fs::write(
        &file,
        concat!(
            "// @generated by smelt.\n",
            "pub enum SmeltUnknown {\n",
            "    Function(Rc<dyn Fn(Vec<SmeltUnknown>)>),\n",
            "}\n",
            "fn program(x: SmeltUnknown) -> SmeltUnknown {\n",
            "    let cb = SmeltUnknown::Function(rc);\n",
            "    x\n",
            "}\n",
        ),
    )
    .unwrap();

    let report = scan_files(&[file]).unwrap().report;
    assert_eq!(report.files_scanned, 1);
    // enum line (1) + Function field (1) inside enum = 2 prelude;
    // signature line has 2; Function construction has 1 legitimate.
    assert!(report.category_total(Category::RuntimePrelude) >= 2);
    assert_eq!(report.category_total(Category::LegitimateBoundary), 1);
    assert_eq!(report.category_total(Category::AvoidableErasure), 2);

    // Re-scanning yields identical output (determinism).
    let json_a = serde_json::to_string(&report).unwrap();
    let report_b = scan_files(&[dir.join("gen.rs")]).unwrap().report;
    let json_b = serde_json::to_string(&report_b).unwrap();
    assert_eq!(json_a, json_b);

    drop(std::fs::remove_dir_all(&dir));
}

/// When the emitter's prelude sentinel is present, everything above it is
/// classified as prelude regardless of the per-line heuristics — so a program
/// signature accidentally sitting above the marker would still be prelude,
/// and a boundary-looking line below it is judged on its own merits.
#[test]
fn marker_defines_authoritative_prelude_boundary() {
    let dir = std::env::temp_dir().join(format!(
        "smelt-unknown-report-marker-{}",
        std::process::id()
    ));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("gen.rs");
    // The pre-marker `fn helper` signature looks like avoidable program
    // erasure, but because it sits above the sentinel the boundary makes it
    // prelude; the post-marker `fn program` signature stays avoidable.
    std::fs::write(
        &file,
        format!(
            concat!(
                "// @generated by smelt.\n",
                "fn helper(x: SmeltUnknown) -> SmeltUnknown {{ x }}\n",
                "{marker}\n",
                "fn program(x: SmeltUnknown) -> SmeltUnknown {{ x }}\n",
            ),
            marker = smelt_codegen_rust::PRELUDE_END_MARKER,
        ),
    )
    .unwrap();

    let report = scan_files(&[file]).unwrap().report;
    // The pre-marker signature (2 occurrences) is prelude; the post-marker
    // program signature (2 occurrences) is avoidable erasure.
    assert_eq!(report.category_total(Category::RuntimePrelude), 2);
    assert_eq!(report.category_total(Category::AvoidableErasure), 2);
    assert_eq!(report.category_total(Category::LegitimateBoundary), 0);

    drop(std::fs::remove_dir_all(&dir));
}

/// A module file names its source in its header, so it holds program code
/// only: a program item the emitter named with its own prefix (a module
/// global's initializer) is measured like any other program code instead of
/// being taken for a runtime helper by its name. Without the header (output
/// that predates it) the name heuristic still decides.
#[test]
fn a_module_file_measures_its_minted_program_items() {
    let dir = std::env::temp_dir().join(format!("smelt-unknown-module-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    assert!(std::fs::create_dir_all(&dir).is_ok(), "temp dir");
    let init =
        "fn smelt_global_init__table__0() -> SmeltUnknown {\n    SmeltUnknown::Number(1.0)\n}\n";
    let module = dir.join("source_main.rs");
    let written = std::fs::write(
        &module,
        format!(
            "// @generated by smelt. Do not edit by hand.\n{header}src/main.ts\nuse super::*;\n\n{init}",
            header = smelt_codegen_rust::MODULE_SOURCE_HEADER,
        ),
    );
    assert!(written.is_ok(), "module file written");
    let report = scan_files(std::slice::from_ref(&module))
        .ok()
        .map(|scan| scan.report);
    let total = |category| {
        report
            .as_ref()
            .map(|scanned| scanned.category_total(category))
    };
    assert_eq!(
        total(Category::RuntimePrelude),
        Some(0),
        "a module file holds no prelude"
    );
    assert_eq!(
        total(Category::AvoidableErasure),
        Some(2),
        "the initializer is program code"
    );

    let legacy = dir.join("legacy.rs");
    assert!(std::fs::write(&legacy, init).is_ok(), "legacy file written");
    let legacy_prelude = scan_files(&[legacy])
        .ok()
        .map(|scan| scan.report.category_total(Category::RuntimePrelude));
    assert_eq!(
        legacy_prelude,
        Some(2),
        "no header: the name heuristic decides"
    );
    drop(std::fs::remove_dir_all(&dir));
}

/// Markdown rendering emits the category table and flags regressions.
#[test]
fn markdown_flags_avoidable_regression() {
    let baseline = UnknownReport {
        version: SchemaVersion::CURRENT,
        files_scanned: 1,
        total: 2,
        category_totals: BTreeMap::from([(Category::AvoidableErasure.as_str().to_owned(), 2usize)]),
        python_totals: BTreeMap::new(),
        shapes: Vec::new(),
        erasure: None,
    };
    let current = UnknownReport {
        version: SchemaVersion::CURRENT,
        files_scanned: 1,
        total: 5,
        category_totals: BTreeMap::from([(Category::AvoidableErasure.as_str().to_owned(), 5usize)]),
        python_totals: BTreeMap::new(),
        shapes: Vec::new(),
        erasure: None,
    };
    let markdown = render_markdown(&current, Some(&baseline));
    assert!(markdown.contains("## Occurrences by category"));
    assert!(markdown.contains("Regression to review"));
    assert!(markdown.contains("rose by 3"));
}

/// No regression note when avoidable erasure holds steady or drops.
#[test]
fn markdown_reports_no_regression_when_flat() {
    let baseline = UnknownReport {
        version: SchemaVersion::CURRENT,
        files_scanned: 1,
        total: 4,
        category_totals: BTreeMap::from([(Category::AvoidableErasure.as_str().to_owned(), 4usize)]),
        python_totals: BTreeMap::new(),
        shapes: Vec::new(),
        erasure: None,
    };
    let current = baseline.clone();
    let markdown = render_markdown(&current, Some(&baseline));
    assert!(markdown.contains("did not increase"));
}

/// Build a [`ScanResult`] fixture with the given avoidable total and per-file
/// tally, for exercising [`detect_regression`] without touching disk.
fn fixture_scan(avoidable: usize, avoidable_by_file: &[(&str, usize)]) -> ScanResult {
    ScanResult {
        report: UnknownReport {
            version: SchemaVersion::CURRENT,
            files_scanned: avoidable_by_file.len(),
            total: avoidable,
            category_totals: BTreeMap::from([(
                Category::AvoidableErasure.as_str().to_owned(),
                avoidable,
            )]),
            python_totals: BTreeMap::new(),
            shapes: Vec::new(),
            erasure: None,
        },
        avoidable_by_file: avoidable_by_file
            .iter()
            .map(|(file, count)| ((*file).to_owned(), *count))
            .collect(),
        source_by_file: BTreeMap::new(),
    }
}

/// A fabricated baseline report carrying just an avoidable total.
fn fixture_baseline(avoidable: usize) -> UnknownReport {
    UnknownReport {
        version: SchemaVersion::CURRENT,
        files_scanned: 1,
        total: avoidable,
        category_totals: BTreeMap::from([(
            Category::AvoidableErasure.as_str().to_owned(),
            avoidable,
        )]),
        python_totals: BTreeMap::new(),
        shapes: Vec::new(),
        erasure: None,
    }
}

/// A scan of nothing cannot judge, with or without a baseline to compare.
#[test]
fn coverage_loss_flags_a_scan_of_no_files() {
    let empty = fixture_scan(0, &[]).report;
    assert!(coverage_loss(&empty, None).is_some());
    assert!(coverage_loss(&empty, Some(&fixture_baseline(0))).is_some());
}

/// Losing up to a tenth of the baseline's files passes; losing more fails,
/// though the smaller scan reports lower erasure and passes [`detect_regression`].
#[test]
fn coverage_loss_flags_a_large_drop_in_files_scanned() {
    let mut baseline = fixture_baseline(4);
    baseline.files_scanned = 100;
    let mut scan = fixture_scan(0, &[("a.rs", 0)]);

    scan.report.files_scanned = 90;
    assert_eq!(coverage_loss(&scan.report, Some(&baseline)), None);
    scan.report.files_scanned = 89;
    let message = coverage_loss(&scan.report, Some(&baseline)).expect("a large drop cannot judge");
    assert!(
        message.contains("89") && message.contains("100"),
        "{message}"
    );
    assert!(detect_regression(&scan, &baseline).is_none());
    scan.report.files_scanned = 150;
    assert_eq!(coverage_loss(&scan.report, Some(&baseline)), None);
}

/// A rise above the baseline is a regression naming the delta and the top
/// offending files, ranked by avoidable count.
#[test]
fn detect_regression_flags_increase_with_top_files() {
    let scan = fixture_scan(10, &[("a.rs", 2), ("b.rs", 7), ("c.rs", 1)]);
    let baseline = fixture_baseline(4);
    let regression = detect_regression(&scan, &baseline).expect("increase is a regression");
    assert_eq!(regression.baseline, 4);
    assert_eq!(regression.current, 10);
    assert_eq!(regression.delta, 6);
    // Ranked by count, most first.
    assert_eq!(regression.top_files[0], ("b.rs".to_owned(), 7));
    assert_eq!(regression.top_files[1], ("a.rs".to_owned(), 2));
    assert_eq!(regression.top_files[2], ("c.rs".to_owned(), 1));
}

/// A flat or falling avoidable count is never a regression.
#[test]
fn detect_regression_ignores_flat_and_decrease() {
    let flat = fixture_scan(4, &[("a.rs", 4)]);
    assert!(detect_regression(&flat, &fixture_baseline(4)).is_none());
    let lower = fixture_scan(2, &[("a.rs", 2)]);
    assert!(detect_regression(&lower, &fixture_baseline(9)).is_none());
}

/// A gate needs a baseline to compare against.
///
/// Old requirement: `--fail-on-regression` without `--baseline` was accepted
/// and exited 0, which let a gate pass without measuring anything. New
/// requirement: clap rejects that command line, and [`detect_regression`]
/// takes a baseline by value, so no path reaches it without one.
#[test]
fn detect_regression_requires_baseline() {
    use clap::Parser as _;
    let gate = [
        "smelt",
        "smelt-unknown-report",
        "src",
        "--fail-on-regression",
    ];
    let error = crate::cli_parser::Args::try_parse_from(gate).expect_err("no baseline");
    assert_eq!(
        error.kind(),
        clap::error::ErrorKind::MissingRequiredArgument
    );
    assert!(error.to_string().contains("--baseline"), "{error}");
}

/// A scanned tree holding `avoidable` erased struct fields.
fn scanned_tree(avoidable: usize) -> tempfile::TempDir {
    let tree = tempfile::tempdir().expect("temp dir");
    let fields = "    value: SmeltUnknown,\n".repeat(avoidable);
    std::fs::write(
        tree.path().join("a.rs"),
        format!("struct S {{\n{fields}}}\n"),
    )
    .expect("source");
    tree
}

/// Run `--update-baseline` over `tree`, returning the gate's verdict.
fn update(tree: &Path, baseline: &Path) -> GatedOutcome {
    unknown_report(&UnknownReportOptions {
        roots: &[tree.to_path_buf()],
        format: ReportFormat::Json,
        baseline: Some(baseline.to_path_buf()),
        update_baseline: true,
        erasure_sidecars: &[],
        groups: &[],
    })
    .expect("report")
}

fn avoidable_in(baseline: &Path) -> usize {
    report::load_json::<UnknownReport>(baseline, "")
        .expect("baseline")
        .category_total(Category::AvoidableErasure)
}

/// A rise in avoidable erasure can never be snapshotted: the old baseline
/// stays byte for byte and the regression is still reported.
#[test]
fn update_baseline_refuses_a_regression() {
    let dir = tempfile::tempdir().expect("temp dir");
    let baseline = dir.path().join("baseline.json");
    update(scanned_tree(1).path(), &baseline);
    assert_eq!(
        avoidable_in(&baseline),
        1,
        "a first update creates the baseline"
    );
    let before = std::fs::read(&baseline).expect("baseline");

    let outcome = update(scanned_tree(3).path(), &baseline);
    assert_eq!(std::fs::read(&baseline).expect("baseline"), before);
    assert!(outcome.regression.is_some());
}

/// A flat or falling count is taken, as the policy's re-snapshot requires.
#[test]
fn update_baseline_takes_a_fall() {
    let dir = tempfile::tempdir().expect("temp dir");
    let baseline = dir.path().join("baseline.json");
    update(scanned_tree(3).path(), &baseline);
    let outcome = update(scanned_tree(1).path(), &baseline);
    assert_eq!(avoidable_in(&baseline), 1);
    assert!(outcome.regression.is_none());
}

/// The top-offenders list is capped so a huge corpus yields a readable message.
#[test]
fn detect_regression_caps_top_files() {
    let files: Vec<(String, usize)> = (0..25)
        .map(|index| (format!("file{index:02}.rs"), index + 1))
        .collect();
    let refs: Vec<(&str, usize)> = files
        .iter()
        .map(|(name, count)| (name.as_str(), *count))
        .collect();
    let scan = fixture_scan(1000, &refs);
    let regression =
        detect_regression(&scan, &fixture_baseline(0)).expect("increase is a regression");
    assert_eq!(regression.top_files.len(), TOP_OFFENDER_LIMIT);
    // The single largest contributor leads.
    assert_eq!(regression.top_files[0].1, 25);
}

/// A property written through an already-erased receiver is a boundary, the
/// write-side twin of `smelt_get_unknown_field`: the dispatch on the
/// receiver's runtime kind, and the value's conversion into the carrier the
/// receiver holds (`let smelt_value = SmeltUnknown::Number(..)`, or the value
/// rendered inline in each arm). A write to a TYPED receiver is a field
/// assignment, so an erased value stored there stays avoidable, as does an
/// erased local beside the dispatch.
#[test]
fn erased_receiver_property_write_is_a_boundary() {
    let through_let = r#"    { let smelt_value = SmeltUnknown::Number(_smelt_tmp_5 as f64); match &mut _smelt_tmp_3 { SmeltUnknown::Object(smelt_map) => { smelt_object_put(smelt_map, "builds".to_owned(), smelt_value.clone()); smelt_object_write_through(smelt_map, "builds", &smelt_value); }, SmeltUnknown::Array(smelt_values) => { smelt_values.set_named_property("builds".to_owned(), smelt_value); }, SmeltUnknown::Function(smelt_function) => { smelt_set_function_property(smelt_function, "builds", smelt_value); }, other => { *other = SmeltUnknown::Object(SmeltObject::new(Vec::from([("builds".to_owned(), smelt_value)]))); } } }"#;
    assert_eq!(
        line_category(through_let, false),
        Category::LegitimateBoundary
    );
    let inline = r#"    match &mut value { SmeltUnknown::Object(smelt_map) => { smelt_object_put(smelt_map, "n".to_owned(), SmeltUnknown::Number(1.0)); }, SmeltUnknown::Array(smelt_values) => { smelt_values.set_named_property("n".to_owned(), SmeltUnknown::Number(1.0)); }, SmeltUnknown::Function(smelt_function) => { smelt_set_function_property(smelt_function, "n", SmeltUnknown::Number(1.0)); }, other => { *other = SmeltUnknown::Object(SmeltObject::new(Vec::from([("n".to_owned(), SmeltUnknown::Number(1.0))]))); } }"#;
    assert_eq!(line_category(inline, false), Category::LegitimateBoundary);
    // A typed `this`: the write is a field assignment, no dispatch.
    let typed_receiver =
        "    self.0.borrow_mut().builds = SmeltUnknown::Number(_smelt_tmp_5 as f64);";
    assert_eq!(
        line_category(typed_receiver, false),
        Category::AvoidableErasure
    );
    // An erased local declared beside the dispatch is judged on its own.
    let beside = format!(
        "    let extra: SmeltUnknown = SmeltUnknown::Null; {}",
        through_let.trim_start()
    );
    let categories = classify_occurrences(&beside, false);
    assert_eq!(
        categories.get(..2),
        Some([Category::AvoidableErasure, Category::AvoidableErasure].as_slice())
    );
    assert!(
        categories
            .iter()
            .skip(2)
            .all(|&category| category == Category::LegitimateBoundary)
    );
}

/// The per-token classifier on lines holding both a boundary and ordinary
/// erasure: the boundary covers the item it belongs to, never its siblings.
/// Under the line method every token below was legitimate.
#[test]
fn mixed_lines_classify_each_token() {
    use Category::{AvoidableErasure as A, LegitimateBoundary as L};
    let cases: [(&str, &[Category]); 8] = [
        // An adapter on one argument does not cover the callee's erased
        // result nor a sibling argument's construction.
        (
            "    let r: SmeltUnknown = is_equal_with(a.into_smelt_unknown(), SmeltUnknown::Number(1.0));",
            &[A, A],
        ),
        // The trait-path spelling of the adapter is itself a boundary token;
        // a parameter beside it is not.
        (
            "    g(IntoSmeltUnknown::into_smelt_unknown(y), z: SmeltUnknown)",
            &[L, A],
        ),
        // A literal's commas and brackets do not split or join items.
        (
            r#"    f(x.into_smelt_unknown(), "a, (b", y: SmeltUnknown)"#,
            &[A],
        ),
        // A match over the adapter's value: its arms test that value.
        (
            "    _t = match (v.clone().into_smelt_unknown()) { SmeltUnknown::Null => false, _ => true };",
            &[L],
        ),
        // A local bound from the adapter carries it to its uses; an
        // unrelated erased local on the same line does not.
        (
            "    let smelt_src = v.into_smelt_unknown(); let n: f64 = match smelt_src { SmeltUnknown::Number(n) => n, _ => 0.0 }; let w: SmeltUnknown = other;",
            &[L, A],
        ),
        // The local an erased callable is built from is that callable's
        // construction; a sibling erased local is not.
        (
            "    { let smelt_method: Rc<dyn Fn(Vec<SmeltUnknown>) -> Out> = Rc::new(move |smelt_args: Vec<SmeltUnknown>| Ok(SmeltUnknown::Undefined)); let extra: SmeltUnknown = SmeltUnknown::Null; SmeltUnknown::Function(smelt_method) }",
            &[L, L, L, A, A, L],
        ),
        // A spaced comparison is not a generic bracket: the comma after it
        // still separates the arguments.
        (
            "    h(a < b, x.into_smelt_unknown(), c: SmeltUnknown)",
            &[A],
        ),
        // A closure's parameter list is one group: the adapter in its body is
        // the closure's value, which `Rc::new` keeps, so the slot's type is
        // the boundary's too.
        (
            "    let smelt_reject: Rc<dyn Fn(&SmeltUnknown)> = Rc::new(move |smelt_error: &SmeltUnknown, smelt_extra: f64| { settle(Err(smelt_throw(smelt_error.clone()))); });",
            &[L, L],
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(classify_occurrences(line, false), expected, "{line}");
    }
}

/// A tag pattern keeps the line method's class: legitimate on a line with a
/// boundary marker, avoidable on one without, so testing a value erased
/// elsewhere never becomes legitimate by itself.
#[test]
fn tag_patterns_follow_the_line_marker() {
    use Category::{AvoidableErasure as A, LegitimateBoundary as L};
    let plain = "    let n: f64 = match x { SmeltUnknown::Number(n) => n, SmeltUnknown::Null | SmeltUnknown::Undefined => 0.0, _ => 1.0 };";
    assert_eq!(line_category(plain, false), Category::AvoidableErasure);
    let marked = "    let n: f64 = match x { SmeltUnknown::Number(n) => n, SmeltUnknown::Function(_) => 0.0, _ => 1.0 }; let y: SmeltUnknown = z;";
    assert_eq!(classify_occurrences(marked, false), [L, L, A]);
}

/// No token is legitimate on a line the line method judged avoidable: a line
/// with no boundary marker is all avoidable, whatever its shape.
#[test]
fn per_token_never_broadens_a_marker_free_line() {
    for line in [
        "    let a: SmeltUnknown = { let b: SmeltUnknown = SmeltUnknown::Null; b };",
        "    match &mut value { SmeltUnknown::Object(smelt_map) => {} _ => {} }",
        "    let f = |x: SmeltUnknown| match x { SmeltUnknown::Bool(b) => b, _ => false };",
    ] {
        assert!(boundary_marker_spans(line).is_empty(), "{line}");
        assert!(
            classify_occurrences(line, false)
                .iter()
                .all(|&category| category == Category::AvoidableErasure),
            "{line}"
        );
    }
}

/// A Python value of no static type counts as erased wherever a `SmeltUnknown`
/// would: its storage and the store that makes one are avoidable, its checked
/// read and its crossings into the erased runtime are boundaries. The report
/// gives its share separately.
#[test]
fn python_values_are_counted_as_erased() {
    let storage = "    let a: SmeltPyValue = SmeltPyTyped::into_py_value(SmeltPyInt::Small(3));";
    assert_eq!(
        classify_program_occurrences(storage),
        vec![Category::AvoidableErasure; 2]
    );
    for boundary in [
        "    let n: SmeltPyInt = smelt_py_value_read::<SmeltPyInt>(&a)?;",
        "    let n: SmeltPyInt = smelt_py_tested_read::<_, SmeltPyInt>(&x)?;",
        "    keep(smelt_py_value_into_erased(a.clone()));",
        "    b = smelt_py_value_from_erased(kept);",
        "    call(smelt_py_value_into_js(a.clone()));",
    ] {
        assert_eq!(
            classify_program_occurrences(boundary),
            vec![Category::LegitimateBoundary],
            "{boundary}"
        );
    }

    let dir = std::env::temp_dir().join(format!(
        "smelt-unknown-report-python-{}",
        std::process::id()
    ));
    drop(std::fs::remove_dir_all(&dir));
    assert!(std::fs::create_dir_all(&dir).is_ok(), "directory created");
    let file = dir.join("gen.rs");
    let source = format!("// source: src/main.py\n{storage}\n    let b: SmeltUnknown;\n");
    assert!(std::fs::write(&file, source).is_ok(), "file written");
    let totals = scan_files(&[file]).ok().map(|scan| {
        let python = scan.report.python_totals.get("avoidable-erasure").copied();
        (
            scan.report.category_total(Category::AvoidableErasure),
            python,
        )
    });
    assert_eq!(totals, Some((3, Some(2))));
    drop(std::fs::remove_dir_all(&dir));
}
