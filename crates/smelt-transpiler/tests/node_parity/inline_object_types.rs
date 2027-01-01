//! Object types written in place (`{ length: number }`) and the literals that
//! give them.

use crate::common::{TestResult, ensure, ensure_eq, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: a value passed or stored at an object type written
/// in place is the object itself, whatever class or interface made it, so a
/// write through either name shows through the other.
///
/// Type preservation, on the same source: such a type is a struct with its
/// fields, not a map from names to values.
#[test]
fn inline_object_types() -> TestResult {
    let program = verified_program("inline_object_types", &[])?;
    let both = generated_fn(&program, "both")?;
    ensure(
        both.contains(".a") && both.contains(".b") && !both.contains(".get(\""),
        format!("the members are read as fields:\n{both}"),
    )
}

/// Behaviour, against Node: `for..in`, `Object.keys`, spread, `in` and `delete`
/// see the properties an object of an inline type has.
#[test]
fn inline_object_enumeration() -> TestResult {
    verified_program("inline_object_enumeration", &[]).map(drop)
}

/// Behaviour, against Node: a literal given to a union of object types is the
/// arm that declares its properties.
#[test]
fn union_literal_arms() -> TestResult {
    verified_program("union_literal_arms", &[]).map(drop)
}

/// Behaviour, against Node: a literal asserted to a type it does not satisfy
/// yet (`{} as Options`) holds what it was given, and is filled in place.
#[test]
fn incomplete_literals() -> TestResult {
    verified_program("incomplete_literals", &[]).map(drop)
}

/// Behaviour, against Node: a class stored in a slot of an object type (a list
/// item, a field, a return value, a default) is the class, not a copy of its
/// statics.
///
/// Type preservation, on the same source: the slot holds the object type.
#[test]
fn class_value_slots() -> TestResult {
    let program = verified_program("class_value_slots", &[])?;
    let bump = generated_fn(&program, "bump")?;
    ensure(
        bump.starts_with("(v: &V)") && !bump.contains("SmeltUnknown"),
        format!("the class is read at the declared type:\n{bump}"),
    )
}

/// Behaviour, against Node: an object handed to a parameter that takes a
/// dictionary or nothing is the caller's object there, so what the callee
/// writes or keeps shows through the caller's name.
///
/// Type preservation, on the same source: the caller's object stays a struct.
#[test]
fn optional_dictionary_arguments() -> TestResult {
    let program = verified_program("optional_dictionary_arguments", &[])?;
    ensure(
        program.contains("let annotated: SmeltRecord")
            && !program.contains("let annotated: SmeltRecord<"),
        "the annotated object is a struct",
    )
}

/// Behaviour, against Node: a member of a `Blob` or a typed array read through
/// an assertion to an object type is the host object's own member.
///
/// Type preservation, on the same source: the member is read at its type.
#[test]
fn asserted_host_members() -> TestResult {
    let program = verified_program("asserted_host_members", &[])?;
    ensure(
        program.contains(".blob_type()") && program.contains(".byte_length()"),
        "the members are the host types' own",
    )
}

/// Behaviour, against Node: an optional member of an asserted value is absent
/// only when the value is nullish or has no such property; a `null` it holds
/// is `null`, and falsy.
#[test]
fn asserted_optional_members() -> TestResult {
    let program = verified_program("asserted_optional_members", &[])?;
    ensure(
        !program.contains("if smelt_unknown_is_undefined(&_smelt_tmp_"),
        "the chain answers the optional member itself",
    )
}

/// Behaviour, against Node: a `Map` keyed by an object type keys on the
/// object, not on what it holds.
///
/// Type preservation, on the same source: the keys are structs.
#[test]
fn object_map_keys() -> TestResult {
    let program = verified_program("object_map_keys", &[])?;
    ensure(
        program.contains("let seen: SmeltJsMap<SmeltRecord")
            && !program.contains("let mut seen: SmeltJsMap<SmeltRecord<"),
        "the map is keyed by the object type",
    )
}

/// Behaviour, against Node: a literal spelled where a type parameter takes it,
/// alone, spread or beside a dictionary, is one object with what the callee
/// sees.
///
/// Type preservation, on the same source: the literal is the struct its
/// callbacks read, and literals differing only in their values share one.
#[test]
fn inline_literal_arguments() -> TestResult {
    let program = verified_program("inline_literal_arguments", &[])?;
    let literals = generated_fn(&program, "literals")?;
    ensure(
        !literals.contains("SmeltUnknown") && !literals.contains("SmeltRecord<"),
        format!("each literal is a struct:\n{literals}"),
    )?;
    let mixed = generated_fn(&program, "mixed")?;
    ensure(
        mixed.contains("|closure_arg_0: &SmeltRecord")
            && !mixed.contains("|closure_arg_0: &SmeltRecord<")
            && !mixed.contains("SmeltList<SmeltUnknown>"),
        format!("the spread lists are one list of structs:\n{mixed}"),
    )?;
    let beside = generated_fn(&program, "beside")?;
    ensure(
        beside.contains("SmeltRecord<JsString, f64>") && !beside.contains("Inner {"),
        format!("a literal beside a dictionary is one:\n{beside}"),
    )
}

/// Behaviour, against Node: an array type with items before its rest holds
/// each item as what it is.
#[test]
fn tuple_rest_items() -> TestResult {
    verified_program("tuple_rest_items", &[]).map(drop)
}

/// Behaviour, against Node: a literal without an annotation holds the class
/// instance it is given, so a write through either shows through the other.
///
/// Type preservation, on the same source: the literal is a struct with a field
/// of the class.
#[test]
fn literal_class_parts() -> TestResult {
    let program = verified_program("literal_class_parts", &[])?;
    let hold = generated_fn(&program, "hold")?;
    ensure(
        hold.contains("cell: Cell") && !hold.contains("SmeltUnknown"),
        format!("the instance is read at its class:\n{hold}"),
    )
}

/// Behaviour, against Node: a list of records handed to a list of
/// dictionaries, on its own or in a spread, hands over the caller's objects,
/// so a write through a dictionary shows through the record and the other way
/// round.
///
/// Type preservation, on the same source: a dictionary spelled with its keys
/// (`{ a: "x", b: "y" }` at `Record<K, V>`) is one dictionary type.
#[test]
fn records_in_lists() -> TestResult {
    let program = verified_program("records_in_lists", &[])?;
    ensure(
        program.contains("fn invert_at_0(obj: &SmeltPropKeyRecord<JsString>)")
            && program.contains("fn invert_at_1(obj: &SmeltPropKeyRecord<f64>)"),
        "each call of a generic over `Record<K, V>` has its own value type",
    )
}

/// Behaviour, against Node: a literal the program keeps as a dictionary (its
/// keys are enumerated), spread into a list of records, is the record there.
#[test]
fn dictionaries_in_lists() -> TestResult {
    verified_program("dictionaries_in_lists", &[]).map(drop)
}

/// Behaviour, against Node: a list of records at a slot of dictionaries is the
/// caller's list. Every change of the list made through either name (`push`,
/// `pop`, `shift`, `unshift`, `splice`, `sort`, `reverse`, `length = n`,
/// `items[i] = v`) shows through the other, during the call and after it, for
/// a list that is kept, nested, or seen as `unknown[]` too.
///
/// Type preservation, on the same source: the caller reads structs and the
/// callee dictionaries of numbers.
#[test]
fn record_dictionary_lists() -> TestResult {
    let program = verified_program("record_dictionary_lists", &[])?;
    ensure(
        program.contains("SmeltList<SmeltRecord<JsString, f64>>")
            && program.contains(".into_linked_list("),
        "a list of records is linked to the list of dictionaries it is passed as",
    )
}

/// Behaviour, against Node: records of a type parameter's values and
/// dictionaries of them spread or concatenated into one list keep their keys.
///
/// Type preservation, on the same source: the list holds dictionaries of `T`.
#[test]
fn spread_record_dictionary() -> TestResult {
    let program = verified_program("spread_record_dictionary", &[])?;
    let join = generated_fn(&program, "join")?;
    ensure(
        join.contains("-> SmeltList<SmeltRecord<JsString, T>>") && !join.contains("SmeltUnknown>"),
        format!("the joined list holds dictionaries of `T`:\n{join}"),
    )?;
    ensure(
        !program.contains("cloned().map(|smelt_value| IntoSmeltUnknown::into_smelt_unknown"),
        "a record joins the dictionaries as one, not erased first",
    )
}

/// Behaviour, against Node: `pick(value, keys)` and `omit(value, keys)` with
/// keys only the run knows answer an object with the keys it found, whatever
/// `Pick<T, K>` and `Omit<T, K>` name.
///
/// Type preservation, on the same source: the result is a struct whose
/// properties may be absent; one whose keys the source fixes has them all.
#[test]
fn keys_left_to_run_time() -> TestResult {
    let program = verified_program("keys_left_to_run_time", &[])?;
    ensure(
        program.contains("a: SmeltPresence<f64>,") && program.contains("name: Option<JsString>,"),
        "a property the call may leave out is optional",
    )?;
    ensure(
        program.contains("let all: SmeltRecord"),
        "a result whose keys a tuple names has the source's own type",
    )
}

/// Behaviour, against Node: a literal given to a type parameter is one object
/// for the callee, its callbacks and the caller.
///
/// Type preservation, on the same source: a literal with the properties of the
/// parameter's bound is that interface.
#[test]
fn generic_literal_types() -> TestResult {
    let program = verified_program("generic_literal_types", &[])?;
    ensure(
        program.contains(": HasLen = longest(") && program.contains(": HasLen = longest_of("),
        "a literal that is its bound is built as the bound",
    )?;
    ensure(
        program.matches("Record<f64> = zip_at_0(").count() == 3,
        "the calls share one instance at the types their literal arguments fix",
    )
}

/// Behaviour, against Node: the class instances listed in the literal a
/// generic class is built from are in the list the class keeps.
#[test]
fn literal_lists_of_instances() -> TestResult {
    verified_program("literal_lists_of_instances", &[]).map(drop)
}

/// Behaviour, against Node: a list literal expected as one of several lists
/// (`A[] | B[]`) is a list of the arm its elements are, alone, nested, and as
/// the property that says which arm of a union the object around it is.
///
/// Type preservation, on the same source: the object is built as that arm.
#[test]
fn list_literals_at_union_arms() -> TestResult {
    let program = verified_program("list_literals_at_union_arms", &[])?;
    let main = generated_fn(&program, "main")?;
    ensure(
        !main.contains("SmeltUnknown::Array(") && !main.contains("SmeltRecord<JsString"),
        format!("no literal is built erased or as a dictionary:\n{main}"),
    )
}

/// Behaviour, against Node: a record read twice out of a list is one object
/// behind `unknown`, compared by `===` or `==`, in the body or in a callee.
///
/// Type preservation, on the same source: the record stays a typed handle.
#[test]
fn erased_record_identity() -> TestResult {
    let program = verified_program("erased_record_identity", &[])?;
    ensure(
        program.contains("struct Row(::std::rc::Rc<"),
        "a record compared behind `unknown` is a shared handle",
    )
}

/// Behaviour, against Node: a named record, or a class instance, passed where
/// the object type is written in place is the same object there: optional,
/// `null`, a nested field, a generic bound, a callback.
///
/// Type preservation, on the same source: the parameter is a struct.
#[test]
fn named_records_at_written_types() -> TestResult {
    let program = verified_program("named_records_at_written_types", &[])?;
    let read = generated_fn(&program, "f")?;
    ensure(
        !read.contains("SmeltRecord<") && !read.contains("SmeltUnknown"),
        format!("the parameter is not a struct:\n{read}"),
    )
}

/// Behaviour, against Node: after two or three tests of one local, a property
/// of the arm they leave together is read, for a named and a written type. A
/// predicate's own type rules out no arm.
///
/// Type preservation, on the same source: the read is not erased.
#[test]
fn arms_left_by_two_tests() -> TestResult {
    let program = verified_program("arms_left_by_two_tests", &[])?;
    for name in ["either", "named"] {
        let read = generated_fn(&program, name)?;
        ensure(
            !read.contains("SmeltUnknown"),
            format!("`{name}` reads an erased property:\n{read}"),
        )?;
    }
    ensure(
        generated_fn(&program, "and")?.contains(": K;"),
        "`and` reads the property off the record",
    )
}

/// Behaviour, against Node: a callee answers new values under the keys of the
/// object it is given, of the type that object holds or of another, or that
/// object's own values under some of its keys.
///
/// Type preservation, on the same source: the new values stay a dictionary of
/// their type.
#[test]
fn values_under_given_keys() -> TestResult {
    let program = verified_program("values_under_given_keys", &[])?;
    ensure(
        program.contains("Record<f64> = map_values_at_0(")
            && program.contains("Record<JsString> = map_values_at_1("),
        "a result of new values is a dictionary of them, from a body at the object's type",
    )
}

/// Rule: where a slot takes several kinds of list and one of them holds
/// anything, that one says nothing of a property of a literal in the list: the
/// property has its own type.
///
/// Behaviour, against Node: the lists hold the literals as they are spelled.
/// Type preservation: a list of records of strings stays one.
#[test]
fn list_arms_beside_an_erased_one() -> TestResult {
    let program = verified_program("list_arms_beside_an_erased_one", &[])?;
    // One beside an erased arm, one beside an arm without the property.
    ensure_eq(
        &program
            .matches("Vec<SmeltRecord<JsString, JsString>> = vec![")
            .count(),
        &2,
        "the lists that keep their own type",
    )
}
