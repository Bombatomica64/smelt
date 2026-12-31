//! The instances of generic declarations: one answer for the same declaration
//! at the same types, however a call reaches it.

use std::collections::BTreeSet;

use crate::common::{TestResult, ensure, ensure_eq, generated_fn};
use crate::{decided_difference_program, verified_program, verify_decided_difference};

/// What every type parameter of these fixtures is bounded by.
const BOUNDS: &str = ": Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static";

/// The signatures of the functions of `program`, without the numbers that tell
/// apart unions and functions of one name, and without [`BOUNDS`].
fn signatures(program: &str) -> BTreeSet<String> {
    program
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub(crate) fn "))
        .filter_map(|line| {
            let end = line.find(['<', '('])?;
            let (name, written) = line.split_at_checked(end)?;
            let signature = written.trim_end_matches([' ', '{']).replace(BOUNDS, "");
            let mut parts = signature.split("SmeltUnion");
            let first = parts.next()?.to_owned();
            let unnumbered = parts.fold(first, |text, part| {
                let after = part.trim_start_matches(|digit: char| digit.is_ascii_digit());
                format!("{text}SmeltUnion{after}")
            });
            let plain = name.trim_end_matches(|last: char| last.is_ascii_digit() || last == '_');
            Some(format!("{plain}{unnumbered}"))
        })
        .collect()
}

/// Checks that `program` declares each of `expected`.
fn ensure_declared(program: &str, expected: &[&str]) -> TestResult {
    let found = signatures(program);
    for signature in expected {
        ensure(
            found.contains(*signature),
            format!("no `{signature}` in {found:#?}"),
        )?;
    }
    Ok(())
}

/// Rule: a generic whose own form does not have the types it states has an
/// instance per type its callers ask for, wherever they ask from: a direct
/// call, another generic, an overload, a member, a returned function.
///
/// Behaviour, against Node: records keep their identity and take writes,
/// shadowed type parameters stay apart, recursion that asks for ever larger
/// types ends, a class method may name its type parameter as its class does.
/// Type preservation: the instances below spell the type they were asked at.
#[test]
fn an_instance_has_the_types_its_callers_ask_for() -> TestResult {
    let program = verified_program(
        "generic_instances",
        &[
            "apply_tuple.ts",
            "blended.ts",
            "erased_into_union.ts",
            "evaluators.ts",
            "filled.ts",
            "foreign.ts",
            "forwarded.ts",
            "gates.ts",
            "grouped.ts",
            "growing.ts",
            "grows_shape.ts",
            "joined.ts",
            "named.ts",
            "pairs.ts",
            "recview.ts",
            "rest_shapes.ts",
            "settings.ts",
            "shadowed.ts",
            "shapes.ts",
            "unions.ts",
            "value_at.ts",
            "value_ident.ts",
        ],
    )?;
    ensure_declared(
        &program,
        &[
            "apply_all<A, R>(f: ::std::rc::Rc<dyn Fn(A) -> R>) -> ::std::rc::Rc<dyn Fn(A) -> R>",
            "either<T>(a: T, b: T) -> T",
            "steps_at(from: f64, to: Option<f64>, value: Option<SmeltUnion>, by: Option<f64>) -> SmeltGenerator<f64, (), SmeltUnknown>",
            "steps_at(from: f64, to: Option<f64>, value: SmeltUnion, by: Option<f64>) -> SmeltGenerator<JsString, (), SmeltUnknown>",
            "swap<A, B>(a: A, b: B, n: f64) -> JsString",
        ],
    )?;
    // The function inside `blended` is lifted out of each body tried for it, and
    // the one kept needs no number to its name. Planted defect (2026-12-27,
    // restored after): a body that is not taken back leaves six more of them,
    // which nothing calls, and three records.
    ensure(
        program.contains("fn blendWithin(") && !program.contains("fn blendWithin_"),
        "a body that was not kept left the function lifted out of it",
    )
}

/// Rule: what one call passes erases that call, not the function. A callback
/// may be left out, held in a list or in an arm of a union, and the callers
/// that know its type keep it.
///
/// Behaviour, against Node: typed and `any` callers of one function side by
/// side. Before, one `any` argument erased the function for every caller, and a
/// class method whose optional callback takes the class's `T` did not compile.
#[test]
fn a_dynamic_caller_erases_its_own_call_only() -> TestResult {
    let program = verified_program(
        "generic_callers",
        &[
            "bounded_mixed.ts",
            "dates.ts",
            "given_callbacks.ts",
            "held_methods.ts",
            "left_out.ts",
            "mixed_callers.ts",
            "overloaded.ts",
        ],
    )?;
    ensure_declared(
        &program,
        &[
            "largest<T>(items: &SmeltList<T>, measure: Option<::std::rc::Rc<dyn Fn(&T) -> f64>>) -> Option<T>",
            "relay<T>(items: &SmeltList<T>, measure: Option<::std::rc::Rc<dyn Fn(&T) -> f64>>) -> Option<T>",
            "passes<T>(value: T, tests: &SmeltList<::std::rc::Rc<dyn Fn(&T) -> bool>>) -> bool",
            "chosen<T>(items: &SmeltList<T>, mut tests: SmeltList<::std::rc::Rc<dyn Fn(&T) -> bool>>) -> SmeltList<T>",
            "through<V>(shelf: &Shelf<V>, read: Option<::std::rc::Rc<dyn Fn(&V) -> JsString>>) -> JsString",
        ],
    )
}

/// Rule: a container narrowed out of a union that may be absent is read as the
/// arm it is.
///
/// Behaviour, against Node: the arm there, the other arm and the absent value
/// at every read. Main refused two of these programs.
#[test]
fn an_arm_beside_an_absence_is_read_as_itself() -> TestResult {
    verified_program("absent_arms", &["narrowed.ts", "narrowed_plain.ts"]).map(drop)
}

/// Rule: a function whose body is tried at a type and does not settle there
/// leaves nothing of the attempt behind.
///
/// Behaviour, against Node: results, exceptions and promises of the wrapped
/// function, called directly and inside other generics.
#[test]
fn an_attempt_that_does_not_settle_leaves_nothing() -> TestResult {
    let program = verified_program("attempted_calls", &[])?;
    ensure_declared(
        &program,
        &[
            "attempted_at(work: ::std::rc::Rc<dyn Fn(Parcel) -> f64>) -> ::std::rc::Rc<dyn Fn(Parcel) -> SmeltUnknown>",
        ],
    )?;
    verified_program("attempted_in_generics", &[]).map(drop)
}

/// Rule: the instances of a program do not depend on the order in which its
/// modules are lowered.
///
/// Behaviour, against Node: the two programs differ in the order of their
/// imports and print the same. Type preservation: they have the same
/// signatures.
#[test]
fn the_order_of_modules_changes_no_instance() -> TestResult {
    let modules = ["depot.ts", "loose.ts", "relay.ts", "typed.ts"];
    let program = verified_program("request_order", &modules)?;
    let reversed = verified_program("request_order_reversed", &modules)?;
    ensure_declared(
        &program,
        &[
            "kept<T>(item: T) -> T",
            "limited<V>(count: f64) -> ::std::rc::Rc<dyn Fn(&V) -> Step<V>>",
            "repeated_at(count: f64, item: SmeltUnion) -> SmeltList<f64>",
            "two_of<W>(item: W) -> SmeltList<W>",
        ],
    )?;
    ensure_eq(
        &signatures(&reversed),
        &signatures(&program),
        "the order of the modules changes the signatures",
    )
}

/// Rule: a call of a generic method with a rest parameter, static or not, is
/// typed by its arguments, as a call of a function is.
///
/// Behaviour, against Node: the list holds the caller's own objects, spread or
/// written. Type preservation: a call at two records answers a list of them,
/// and only the call given an `unknown` answers erased values.
#[test]
fn a_rest_method_answers_the_types_of_its_arguments() -> TestResult {
    let program = verified_program("generic_rest_methods", &[])?;
    for call in [
        ": SmeltList<Order> = bag.gather(",
        ": SmeltList<f64> = bag.after(",
        ": SmeltList<Order> = Bag::<SmeltUnknown>::all(",
        ": Option<Order> = Bag::<SmeltUnknown>::last(",
        ": SmeltList<SmeltUnknown> = smelt_alias_erased_generic_list(bag.gather(",
    ] {
        ensure(
            program.contains(call),
            format!("no `{call}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: a list of callbacks crosses a generic call as itself, never as a copy
/// whose callbacks are adapted: a function type held in a list that a generic
/// takes is called one way in the whole program.
///
/// Behaviour, against Node: a callback added, replaced or dropped on either
/// side, also by a callback while the list is walked, is seen by the other,
/// through a function, a method, a static method and a list of lists.
///
/// Planted defect (2026-12-27, restored after): adapting each callback of a
/// list whose two forms already agree printed `1 2` for `11 2` in the walk.
#[test]
fn a_list_of_callbacks_crosses_a_generic_call_as_itself() -> TestResult {
    for name in [
        "generic_callback_lists",
        "generic_callback_lists_in_methods",
        "method_callback_list",
    ] {
        let program = verified_program(name, &[])?;
        ensure(
            !program.contains("let smelt_callbacks: SmeltList<_>"),
            format!("`{name}` copies a list of callbacks:\n{program}"),
        )?;
    }
    Ok(())
}

/// Rule: a union of two generic records is generic itself, so a function that
/// maps one arm and hands the other on has one body for all its callers.
///
/// Behaviour, against Node: numbers and two record types in the arms, a mapped
/// result mapped again, and the untouched arm holds the object that came in.
/// Before, the caller gave the function a union of erased records, which did
/// not compile.
#[test]
fn a_union_of_generic_records_is_mapped_at_its_own_types() -> TestResult {
    let program = verified_program("generic_result_union", &[])?;
    ensure_declared(
        &program,
        &[
            "map<T, U, E, F0: Fn(&T) -> U + ?Sized>(result: SmeltUnion<T, E>, change: &F0) -> SmeltUnion<E, U>",
            "or<T, E>(result: &SmeltUnion<T, E>, fallback: &T) -> T",
        ],
    )
}

/// Rule: a callback that answers its slot's generic union at the types of the
/// call says what they are, though the program's own union of those types is
/// another enum: the answer enters the callee's arm by arm.
///
/// Behaviour, against Node: a step made by a generic function, one written out,
/// one over two type parameters, through a function and a method, and the same
/// steps over items of no static type. On main the program does not compile.
///
/// Planted defects (2026-12-27, each restored after): such a callback not taken
/// as evidence makes the typed calls at the erased value; its answer converted
/// as any other value does not compile (`E0308`); an erased call that does not
/// know a record's arm by its name does not either.
#[test]
fn a_callback_answers_the_generic_union_of_its_slot() -> TestResult {
    let program = verified_program("generic_union_callbacks", &[])?;
    ensure_declared(
        &program,
        &[
            "drained<T, F0: Fn(&T, f64, &SmeltList<T>) -> SmeltUnion<T> + ?Sized>(items: &SmeltList<T>, take: &F0) -> SmeltList<T>",
        ],
    )?;
    ensure(
        program.contains(": SmeltList<f64> = drained(&_smelt_tmp"),
        format!("the typed call is at an erased value:\n{program}"),
    )
}

/// Rule: a call of an overload is typed by what the checker resolved it to,
/// also where the arguments alone do not say: a type parameter its bound stands
/// for, one only the returned function takes, one a function that answers
/// nothing gives. A type nothing declares is no reason for a body per call.
///
/// Behaviour, against Node: data first and data last, an empty list, two record
/// types, a fallback that answers `undefined`, a value that is absent although
/// its type, which nothing declares, does not say so.
///
/// Planted defects (2026-12-27, each restored after): a call that binds no type
/// parameter taken for the declaration itself calls the erased `average`; a
/// result inferred without the parameters of the function it is adapts
/// `passes(..)` to an erased argument; a fallback inferred from the arguments
/// alone leaves `text` erased; a value of an undeclared type excused as a
/// caught one gives `spread` a body per call; a condition decided at a branch nothing
/// declares gives `JSON.stringify` a value that cannot be absent.
#[test]
fn an_overload_is_typed_where_the_arguments_leave_it_open() -> TestResult {
    let program = verified_program("overload_results", &[])?;
    ensure_declared(
        &program,
        &["average_at(data: &SmeltList<f64>) -> Option<f64>"],
    )?;
    for typed in [
        ": Option<f64> = average_at_0(",
        " = passes_overload_1::<f64>(by_number",
        "let text: Option<JsString>;",
    ] {
        ensure(
            program.contains(typed),
            format!("no `{typed}` in:\n{program}"),
        )?;
    }
    for erased in [
        "= average(",
        "fn spread_at",
        "_smelt_adapted_callback = passes_",
    ] {
        ensure(
            !program.contains(erased),
            format!("`{erased}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a generic method or function given a dictionary of
/// lists of callbacks works on the caller's dictionary: what it pushes to a list
/// and the property it writes are read by the caller.
///
/// Type preservation: the type parameter is a Rust generic, as where the list is
/// the parameter itself, and no callback is wrapped.
///
/// Planted defect (2026-12-27, restored after): what a dictionary holds not
/// looked at.
#[test]
fn a_dictionary_of_callbacks_is_the_callers() -> TestResult {
    let program = verified_program("callback_dictionaries", &[])?;
    for lifted in ["fn each<T", "fn first<T"] {
        ensure(
            program.contains(lifted),
            format!("no `{lifted}` in:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("smelt_adapted"),
        format!("a callback is wrapped in:\n{program}"),
    )
}

/// Behaviour, against Node: what a generic function answers where its declared
/// result is a type only at a call (`Exclude<T, S>`): the numbers left of
/// `string | number` are added, not joined, in a tuple, a list, a record, a
/// promise and an interface.
///
/// Type preservation: such a call is of an instance whose result is that type.
///
/// Planted defects (2026-12-27, each restored after): the closer result of the
/// checker not taken; records not compared by their properties; a parameter only
/// the result names not bound; an async function's result compared as the
/// promise.
#[test]
fn a_result_is_as_narrow_as_the_call_makes_it() -> TestResult {
    let program = verified_program("narrowed_results", &[])?;
    ensure_declared(
        &program,
        &[
            "first_left_at(data: &SmeltList<SmeltUnion>, test: &dyn Fn(SmeltUnion) -> bool) -> Option<f64>",
            "halves_at(data: &SmeltList<SmeltUnion>, test: &dyn Fn(SmeltUnion) -> bool) -> Halves<JsString, f64>",
            "parts_at(data: &SmeltList<SmeltUnion>, test: &dyn Fn(SmeltUnion) -> bool) -> (SmeltList<JsString>, SmeltList<f64>)",
        ],
    )?;
    for named in ["pub(crate) fn grouped_at_", "pub(crate) async fn later_at_"] {
        ensure(
            program.contains(named),
            format!("no `{named}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a value a callback typed `any` answers is what the
/// callback gave, though the function that returns it calls it a `T`.
///
/// Type preservation: `T` is no Rust type there, since nothing checked it.
#[test]
fn an_unchecked_answer_is_no_value_of_the_parameter() -> TestResult {
    let program = verified_program("unchecked_answers", &[])?;
    for name in ["with_default", "apply", "direct", "held"] {
        ensure(
            !program.contains(&format!("fn {name}<")),
            format!("`{name}` is generic in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a sort without a comparator, or with one that is
/// absent, orders by text, and every sort puts `undefined` last without asking
/// the comparator: `sort` and `toSorted`, of a type parameter and of any other
/// type.
///
/// Type preservation: a function that sorts a `T[]` keeps `T`; one that leaves
/// a gap in it first does not, since a gap of a typed list is no `undefined`.
#[test]
fn a_sort_orders_any_item_by_its_text() -> TestResult {
    let program = verified_program("generic_sort", &[])?;
    for name in ["sorted", "always", "plain", "copied", "copy_plain"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic in:\n{program}"),
        )?;
    }
    ensure(
        !program.contains("fn pad<"),
        format!("`pad` is generic in:\n{program}"),
    )
}

/// Behaviour, against Node: the properties of an object given as a `T`, a
/// `T | null | undefined` or a `T | null` are read by a computed key, its keys
/// are listed and it is seen as a dictionary, inside closures too; the lists a
/// generic function filters are spread into another.
///
/// Type preservation: a function that only does this keeps `T`: what it reads
/// is asked of the erased copy.
#[test]
fn an_object_of_a_kept_parameter_is_read_by_its_keys() -> TestResult {
    let program = verified_program("kept_parameter_objects", &[])?;
    for name in ["find_last_key", "size_of", "zip_all", "zip_some"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: `func.apply(this, args)` with the `Parameters<F>` of
/// a function that has an optional parameter gives it as many arguments as the
/// list holds.
///
/// Type preservation: at a call the list has the types of the parameters, in
/// what the function returns and in the closure that is it.
#[test]
fn a_shared_argument_list_is_one_list_in_an_instance() -> TestResult {
    let program = verified_program("shared_argument_lists", &[])?;
    ensure(
        signatures(&program).iter().any(|signature| {
            signature.starts_with("spread_at") && signature.contains("&SmeltList<Option<f64>>")
        }),
        format!("`spread` has no typed instance in:\n{program}"),
    )
}

/// Behaviour, against Node: a list the checker calls `void[]` holds what the
/// callbacks answered, not `undefined`.
#[test]
fn an_element_of_type_void_is_any_value() -> TestResult {
    verified_program("void_elements", &[]).map(drop)
}

/// Behaviour, against Node: a generic function given as a value to what collects
/// its arguments (`(...args: never) => unknown`) takes each argument as itself.
/// `T` is what one argument is, not the list of them, and `never` says nothing
/// of it. What the function returns is made once.
#[test]
fn a_function_value_takes_the_arguments_a_rest_collects() -> TestResult {
    verified_program("function_values_and_rest_slots", &[]).map(drop)
}

/// Behaviour, against Node: an element past the last of a `[...T]` is
/// `undefined`, in an instance as in the generic function.
#[test]
fn an_open_tuple_has_no_element_past_its_last() -> TestResult {
    verified_program("open_tuple_gaps", &[]).map(drop)
}

/// Behaviour, against Node: an instance takes `null` and `undefined` where its
/// generic original does, whose body asks for them.
///
/// Type preservation: the instance is still typed.
#[test]
fn an_instance_takes_the_absent_value_its_body_asks_for() -> TestResult {
    let program = verified_program("instances_take_absent_values", &[])?;
    ensure(
        signatures(&program)
            .iter()
            .any(|signature| signature.starts_with("listed_at") && signature.contains("Option<")),
        format!("`listed` has no typed instance that takes an absent value in:\n{program}"),
    )
}

/// Behaviour, against Node: a function with members of its own keeps them where
/// only a function is asked for.
#[test]
fn a_callable_object_keeps_its_members_as_a_function() -> TestResult {
    verified_program("callable_object_arguments", &[]).map(drop)
}

/// Behaviour, against Node: the object a generic function returns as its `T` is
/// the one it put in a list, so a shared part is copied once.
#[test]
fn an_object_returned_as_a_type_parameter_is_that_object() -> TestResult {
    verified_program("shared_copies", &[]).map(drop)
}

/// Behaviour, against Node: untyped code that holds a generic function may call
/// it with any value, whichever instance of it the program names first.
#[test]
fn a_generic_function_held_untyped_takes_any_value() -> TestResult {
    verified_program("erased_generic_values", &[]).map(drop)
}

/// Behaviour, against Node: such a function is called with any value wherever an
/// untyped function type holds it, however it takes its own parameters.
#[test]
fn a_generic_instance_is_called_through_every_untyped_function_type() -> TestResult {
    verified_program("declared_callables", &[]).map(drop)
}

/// Behaviour, against Node: such a function was in a typed place first, a
/// constant, a captured variable, a field or an answer. The place is read once,
/// absent where it is absent, and the function keeps its one identity.
///
/// Type preservation: the typed place still holds the instance.
#[test]
fn a_generic_instance_erased_late_is_its_declaration() -> TestResult {
    let program = verified_program("late_erased_instances", &[])?;
    ensure(
        program.contains("step: ::std::rc::Rc<dyn Fn(f64) -> f64>"),
        format!("`step` is not a function of numbers in:\n{program}"),
    )
}

/// Behaviour, against Node: a variable that got another function since is given
/// to untyped code as that one.
#[test]
fn a_reassigned_function_is_erased_as_what_it_holds() -> TestResult {
    verified_program("reassigned_functions", &[]).map(drop)
}

/// Behaviour, against Node: a call whose answer is only used untyped is still
/// made, once.
#[test]
fn a_call_that_answers_a_generic_function_is_made_once() -> TestResult {
    verified_program("erased_answers", &[]).map(drop)
}

/// Behaviour, against Node: a function in an optional place that a test found
/// present is the one that is called.
#[test]
fn a_present_optional_function_is_lent_as_it_is() -> TestResult {
    verified_program("present_optional_callbacks", &[]).map(drop)
}

/// Behaviour, against Node: `Object.keys` of a type parameter's value, which a
/// type guard found to be an object, whatever it is called with.
#[test]
fn the_keys_of_a_generic_optional_are_read() -> TestResult {
    verified_program("keys_of_a_generic_optional", &[]).map(drop)
}

/// A known defect, not a decision: Node's output is the right one. Where a value
/// can be one of several functions, or is inside a list or an object, untyped
/// code gets the generic function at the instance it was read at, which turns a
/// text into `NaN`.
///
/// What would fix it: each instance linked to its declared value when it is
/// made, and looked up where a function is erased. No library in the corpora has
/// such a place, so nothing pays for that yet.
#[test]
fn a_generic_instance_that_is_not_one_known_function_is_not_its_declaration() -> TestResult {
    verify_decided_difference("late_erased_differences")
}

/// Behaviour, against Node: a callback a generic call leaves out, or passes
/// behind an absence or in a list, has the call's types whatever is called.
#[test]
fn a_generic_call_passes_or_omits_callbacks_at_its_own_types() -> TestResult {
    verified_program("omitted_callbacks", &[]).map(drop)
}

/// Behaviour, against Node: a parameter of type `never` holds the value untyped
/// code passes for it, and so does an instance chosen by such a parameter.
#[test]
fn a_never_slot_holds_what_untyped_code_puts_there() -> TestResult {
    verified_program("never_slots", &[]).map(drop)
}

/// Behaviour, against Node: a generic function given for a callback with an
/// untyped parameter stays at its own signature, so the result of the call is
/// not converted to what the callback before it is only said to answer.
#[test]
fn a_function_given_for_an_untyped_callback_claims_no_instance() -> TestResult {
    verified_program("flow_of_claims", &[]).map(drop)
}

/// Behaviour, against Node: an element past the end of a list is `undefined`
/// where a local closure or another function of the program answers it, and so is
/// a variable no path assigned, which the source reads as `best!`.
///
/// Type preservation: a function that never asks keeps its type parameter.
#[test]
fn a_missing_answer_and_an_unassigned_variable_are_undefined() -> TestResult {
    let program = verified_program("missing_answers", &[])?;
    ensure(
        program.contains("fn chosen<T: "),
        format!("`chosen` is not generic in:\n{program}"),
    )?;
    let unset = generated_fn(&program, "unset")?;
    ensure(
        unset.contains("Option<SmeltList<f64>>"),
        format!("`row` is no optional list in:\n{unset}"),
    )
}

/// Behaviour, against Node: a tested answer is `undefined` for an element past
/// the end of a list whatever way the function reaches the call: a variable that
/// holds one of several, an object, a list, a parameter, a method.
///
/// Type preservation: where every function the call may reach answers a value,
/// the body keeps its types.
#[test]
fn a_missing_answer_is_undefined_whatever_function_the_call_finds() -> TestResult {
    let program = verified_program("missing_answers_of_any_function", &[])?;
    for name in ["present", "narrowed"] {
        ensure(
            program.lines().any(|line| {
                line.contains(&format!("fn {name}_at_")) && line.contains("SmeltList<f64>")
            }),
            format!("`{name}` has no body at typed lists in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a tested answer is `undefined` for an element that is not
/// there whatever expression hands it on: a choice, `&&`, an assignment, a field or an
/// item of something made on the way.
#[test]
fn a_missing_answer_is_undefined_whatever_expression_hands_it_on() -> TestResult {
    verified_program("missing_answers_of_every_expression", &[])?;
    Ok(())
}

/// Behaviour, against Node: so it is where the answer is awaited, yielded by a
/// generator, or read from a field of a record or of a class.
#[test]
fn a_missing_answer_is_undefined_awaited_and_yielded() -> TestResult {
    verified_program("missing_answers_awaited_and_yielded", &[])?;
    Ok(())
}

/// Behaviour that differs from Node on purpose (the decision of 24 December in
/// `docs/null-and-undefined.md`): a function that returns `xs.find(f)!` or
/// `xs.pop()!` throws a `TypeError` where there is none, also at a test of its
/// answer. JavaScript hands `undefined` on.
#[test]
fn an_asserted_answer_that_is_missing_throws() -> TestResult {
    verify_decided_difference("asserted_answers_are_missing")
}

/// Behaviour that differs from Node on purpose (the same decision): an item a
/// pattern takes past the end of a list is the element type's default where a
/// value is required, as `xs[i]` is. Tested or printed it is `undefined`.
///
/// Type preservation: the item keeps its type, whatever kind of key names it.
#[test]
fn a_destructured_item_past_the_end_is_what_an_indexed_one_is() -> TestResult {
    let program = decided_difference_program("destructured_items_past_the_end")?;
    for name in ["list", "keyed"] {
        ensure(
            generated_fn(&program, name)?.contains("let it: Option<SmeltList<f64>>"),
            format!("`{name}` does not hold a typed item that may be absent in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a number is a key of an object pattern (`{ 0: x }`)
/// for a list, a tuple, a dictionary, a string and a type that declares it, with
/// a default, beside a rest element, in a parameter and in an assignment.
///
/// Type preservation: the items a function reads so keep their types.
#[test]
fn a_number_is_a_key_of_a_pattern() -> TestResult {
    let program = verified_program("numeric_pattern_keys", &[])?;
    let inner = generated_fn(&program, "inner")?;
    ensure(
        !inner.contains("SmeltUnknown"),
        format!("`inner` erases an item in:\n{inner}"),
    )
}

/// Behaviour, against Node: an options record is read, tested and called.
///
/// Type preservation: a record that only has functions which give a `T`, and
/// fields that name none, has no `T` in it that could be missing. So the
/// functions that read it keep their type parameter. So does one whose closure
/// only captures what may hold a missing `T`, and a `T | undefined` is asked
/// whether it is there without a copy.
#[test]
fn options_that_hold_no_value_of_a_parameter_keep_it() -> TestResult {
    let program = verified_program("options_of_a_kept_parameter", &[])?;
    for name in ["start", "named", "reader"] {
        let body = generated_fn(&program, name)?;
        ensure(
            !body.contains("SmeltUnknown>") && !body.contains("&SmeltUnknown"),
            format!("`{name}` erases its parameter in:\n{body}"),
        )?;
    }
    ensure(
        program.contains("fn lazily<T"),
        format!("`lazily` erases its parameter in:\n{program}"),
    )?;
    let keyed = generated_fn(&program, "keyed")?;
    ensure(
        keyed.contains("made.smelt_is_undefined_tag()"),
        format!("`keyed` copies the key to ask whether it is there in:\n{keyed}"),
    )
}

/// Behaviour, against Node: a function made in a generic body is called with an
/// element past the end of a list, by the body or by a function it is given to,
/// and tells that it is not there. Wherever it was put in between: a variable, a
/// record, a list, an object literal, another function.
#[test]
fn a_function_made_here_is_called_with_a_missing_element() -> TestResult {
    verified_program("functions_called_with_a_missing_element", &[])?;
    Ok(())
}

/// Behaviour, against Node: an element past the end of a `U[]` is `undefined` in a
/// value of another parameter it can become: by a bound (`U extends T`, two of
/// them, a guard), through an erased variable, by a function it is given to.
#[test]
fn a_missing_element_becomes_one_of_another_parameter() -> TestResult {
    verified_program("missing_elements_of_related_parameters", &[])?;
    Ok(())
}

/// Behaviour, against Node: a function that erases its type parameter takes a record
/// literal, whose type the checker names for it, and leaves a missing element there.
#[test]
fn a_literal_is_built_for_an_erased_parameter() -> TestResult {
    verified_program("literals_for_an_erased_parameter", &[])?;
    Ok(())
}

/// Behaviour, against Node: a test finds a missing element only where one was put
/// in the variable before: around a loop, through a `catch`, a closure, a caller,
/// a default, a record that an earlier call filled.
///
/// Type preservation: a function whose tests all come first keeps its parameter.
#[test]
fn a_test_before_a_missing_element_finds_the_argument() -> TestResult {
    let program = verified_program("tests_before_a_missing_element", &[])?;
    ensure(
        program.contains("fn fold_later<T: ") && program.contains(" U: "),
        format!("`fold_later` is not generic in both in:\n{program}"),
    )?;
    ensure(
        program.contains("fn with_later<R: "),
        format!("`with_later` is not generic in:\n{program}"),
    )?;
    // An earlier call may have put one in the list `given` is.
    ensure(
        !program.contains("fn told_first<T: "),
        format!("`told_first` is generic in:\n{program}"),
    )
}

/// Behaviour, against Node: a missing element put in a list through a new
/// container that holds it is found in the list.
#[test]
fn a_new_container_shares_the_lists_in_it() -> TestResult {
    verified_program("missing_elements_through_new_containers", &[])?;
    Ok(())
}

/// Behaviour, against Node: a new list has the items of the one it was made from, and
/// nothing else of it: items that are lists or records at the call, that a bound or a
/// cast says are, a second name for the new list, a wider element type.
///
/// Type preservation: copying a list needs no erased value.
#[test]
fn a_new_list_shares_only_its_items() -> TestResult {
    let program = verified_program("new_lists_share_their_items", &[])?;
    ensure(
        program.contains("fn both<E: "),
        format!("`both` is not generic in:\n{program}"),
    )?;
    // What a cast finds in an item of the one list may be missing in the other.
    ensure(
        !program.contains(
            "fn casted<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + 'static, U",
        ) && !program.contains("fn by_call<")
            && !program.contains("fn as_itself<"),
        format!("an item seen through a cast is typed in:\n{program}"),
    )
}

/// Behaviour, against Node: a function made in a called function has what that
/// function was given: a missing element it is called with is found there. So is one
/// given as it is read, and one given to a function kept in a list or a record.
#[test]
fn a_function_made_in_a_call_is_called_with_a_missing_element() -> TestResult {
    verified_program("functions_a_called_function_made", &["sinks.ts"])?;
    Ok(())
}

/// Behaviour, against Node: an element past the end of a `T[]` is `undefined`
/// where any value is taken: a variable, an item, an argument.
#[test]
fn a_missing_element_is_undefined_in_an_erased_place() -> TestResult {
    verified_program("missing_elements_in_erased_places", &[])?;
    Ok(())
}

/// Behaviour, against Node: a value of a type parameter is a key, an index, a
/// separator, and an object whose keys, values and properties are read.
///
/// Type preservation: each function keeps its type parameter.
#[test]
fn a_value_of_a_kept_parameter_is_read_with() -> TestResult {
    let program = verified_program("kept_parameter_reads", &[])?;
    for name in ["keys_of", "values_of", "field", "field_or", "has", "always"] {
        ensure(
            program.contains(&format!("fn {name}<T: ")),
            format!("`{name}` is not generic in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a function given as a value puts an item, or a missing one,
/// in a list it is called with, which is the caller's own.
///
/// Type preservation: `folded` keeps its parameter, though the function it calls takes
/// an argument of no type beside one.
#[test]
fn a_function_given_as_a_value_fills_the_lists_it_is_called_with() -> TestResult {
    let program = verified_program("lists_an_unknown_function_fills", &[])?;
    ensure(
        program.contains("fn folded<T: "),
        format!("`folded` is not generic in:\n{program}"),
    )
}

/// Behaviour, against Node: code that reads an element of a type parameter and tests it
/// is told whether there is one, whatever the parameter is, in a class or a function.
///
/// Type preservation: the class stays generic and holds the element as `Option<T>`, as a
/// hand port would. Nothing of it is untyped.
#[test]
fn a_tested_element_of_a_type_parameter_is_an_option() -> TestResult {
    let program = verified_program("tested_element_of_a_type_parameter", &[])?;
    for expected in [
        "let found: Option<T>",
        "fn count<T: ",
        "fn asked_again<T: ",
        "fn find_in<T: ",
        "fn handed<T: ",
    ] {
        ensure(
            program.contains(expected),
            format!("`{expected}` is not in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a closure hands the list it is given to a function that fills
/// it, and says whether its item is there, for each way the filler and the closure may be
/// made and called. A callback that answers a record is called at an erased parameter.
///
/// Types: `watched` keeps its parameter. Only its caller calls the closure it answers, and
/// the filler is the caller's too, so what comes back out of the list is as well.
#[test]
fn a_list_lent_through_a_closure_costs_no_parameter() -> TestResult {
    let program = verified_program("a_list_lent_through_a_closure", &[])?;
    for (name, is_generic) in [
        ("watched", true),
        ("watched_here", false),
        ("each_here", false),
        ("left_here", false),
        ("watched_own", false),
        ("watched_made", false),
        ("watched_by", false),
    ] {
        ensure(
            program.contains(&format!("fn {name}<T: ")) == is_generic,
            format!("`{name}` is generic, or is not, where it was the other way:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: an instance seen at `unknown` answers a method by the name the
/// source gives it, `itemCount`, on the object it is and not on the view's empty cell.
#[test]
fn a_widened_instance_answers_a_camel_case_method() -> TestResult {
    verified_program("camel_case_method_of_a_widened_class", &[]).map(|_| ())
}

/// Rule: `structuredClone` of an instance of a generic record or class copies each field
/// at the type the instance has it.
///
/// Behaviour, against Node: nested instances, one object seen twice, a cycle, a
/// property the type does not declare, a value of a type parameter, and a function
/// inside, which throws. Type preservation: a copy is made by the record's own impl,
/// not through an untyped value.
#[test]
fn structured_clone_of_a_generic_record() -> TestResult {
    let program = verified_program("structured_clone_of_a_generic_record", &[])?;
    for name in ["Box_<T>", "Pair<A, B>", "Tree<T>", "Cell<T>"] {
        ensure(
            program.contains(&format!("> SmeltStructuredClone for {name} where")),
            format!("`{name}` has a copy of its own:\n{program}"),
        )?;
    }
    Ok(())
}
