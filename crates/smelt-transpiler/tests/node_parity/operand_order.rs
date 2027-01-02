//! What a write names, and when: its object and its key are evaluated before
//! the value, and an object changed in place is not written back to its place.

use crate::common::{TestResult, ensure, generated_fn, generated_method};
use crate::verified_program;

/// Behaviour, against Node: a write and a call that changes its receiver use
/// the object and the key named before the value and the arguments run, over
/// lists, records, fields, maps, sets, module bindings and nested receivers,
/// whether the later write is an expression, a branch or a closure's.
/// `xs[i] = (i = 2, 7)` used to write `xs[2]`, and `xs.push((xs = [], 4))` to
/// push onto the new list.
///
/// Type preservation, on the same source: a write whose operands nothing later
/// writes (`plain`) copies none of them.
#[test]
fn assignment_order() -> TestResult {
    let program = verified_program("assignment_order", &[])?;
    let plain = generated_fn(&program, "plain")?;
    ensure(
        !plain.lines().any(|line| {
            line.contains("_smelt_tmp_") && (line.ends_with("= xs;") || line.ends_with("= i;"))
        }) && !plain.contains("xs.clone()"),
        format!("a write nothing disturbs holds a copy:\n{plain}"),
    )
}

/// Behaviour, against Node: a list, a record, a map, a set and an object
/// changed in place through a field, an element, a record entry, a union or a
/// module binding leave the field alone, so it keeps what the value or an
/// argument put there. A write to a tuple reaches its field: a tuple written in
/// place is a list the field shares, and one of a type parameter (`Slot<T>`),
/// which stays a Rust tuple, is stored back. The old object used to be stored
/// back over the new one.
///
/// Type preservation, on the same source: only the tuple of `Slot` is stored
/// back, and the class whose list changes in place stays a shared handle, so
/// an erased view of it sees the change.
#[test]
fn shared_receivers() -> TestResult {
    let program = verified_program("shared_receivers", &[])?;
    for (name, text) in [
        ("calls", generated_method(&program, "calls")?),
        ("writes", generated_method(&program, "writes")?),
        ("add", generated_method(&program, "add")?),
        ("through", generated_fn(&program, "through")?),
    ] {
        ensure(
            ![
                "items", "names", "seen", "inner", "grid", "maybe", "node", "rec",
            ]
            .iter()
            .any(|field| text.contains(&format!(".{field} = "))),
            format!("`{name}` stores a shared object back into its field:\n{text}"),
        )?;
    }
    let tuples = generated_method(&program, "tuples")?;
    ensure(
        !tuples.contains(".pair = ")
            && !tuples.contains(".nested = ")
            && tuples.contains("self.0.borrow().pair.set_index("),
        format!("a written tuple is not the list its field holds:\n{tuples}"),
    )?;
    let count = generated_method(&program, "count")?;
    ensure(
        count.contains(".entry = "),
        format!("a written tuple is not stored back into its field:\n{count}"),
    )?;
    for class in ["Bag", "Shelf"] {
        ensure(
            program.contains(&format!("struct {class}(::std::rc::Rc<")),
            format!("`{class}` changes in place but is no handle:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a change of a container read out of an erased
/// object (hono's `handlerSet.params[key] = ..` on an intersection), out of a
/// class's erased statics, or through a wider view of a generic instance
/// reaches the object, and a module binding assigned through a pattern takes
/// the new value. The read converts the container in the first three, and the
/// fourth replaces it, so each has to be stored although its type is a handle.
///
/// Type preservation, on the same source: a generic instance stores a field
/// back only when it is a view, and `Stack<number>` itself never does.
#[test]
fn converted_receivers() -> TestResult {
    let program = verified_program("converted_receivers", &[])?;
    let fill = generated_fn(&program, "fill")?;
    ensure(
        fill.contains("if stack.smelt_is_view() {"),
        format!("a view's converted field is not stored back:\n{fill}"),
    )?;
    let put = generated_method(&program, "put")?;
    ensure(
        !put.contains(".items = ") && !put.contains("smelt_is_view() {\n    (*"),
        format!("an instance stores its own list back:\n{put}"),
    )
}

/// Behaviour, against Node: the right side of a write removes the object the
/// left side read, from a list (`pop`, `shift`, `splice`, `length = 0`, a new
/// list), a map, a record or a field. The write reaches the removed object and
/// the container stays as the right side left it. `xs[2].v += xs.pop().v` used
/// to put the popped object back.
#[test]
fn removed_targets() -> TestResult {
    let program = verified_program("removed_targets", &[])?;
    let pop = generated_fn(&program, "via_pop")?;
    ensure(
        !pop.contains("smelt_assign_index"),
        format!("a written element is stored back into its list:\n{pop}"),
    )
}

/// Behaviour, against Node: a read that runs a getter runs it at its own place
/// among the operands of a call, an operator, a template, a literal, a `new` and
/// an assignment. The getter is a class's, an inherited one, an object literal's,
/// or one behind an interface or `?.`, and it writes a field, a module binding, a
/// local or a list that the operands around it read. A class getter used to stop
/// the program ("already borrowed"), and `m?.next` did not compile.
///
/// Type preservation, on the same source: a getter keeps its declared type, and
/// two side by side are each read once, in the order of the source.
#[test]
fn getter_order() -> TestResult {
    let program = verified_program("getter_order", &[])?;
    let area = generated_fn(&program, "area")?;
    ensure(
        area.contains("-> f64")
            && area.matches("__smelt_get_").count() == 2
            && area.find("__smelt_get_width()") < area.find("__smelt_get_height()"),
        format!("two getters side by side are not read once, in order:\n{area}"),
    )?;
    let same_whenever = generated_fn(&program, "same_whenever")?;
    ensure(
        !same_whenever.contains("= smelt_record_property("),
        format!("a read is held ahead of a sibling no getter can change:\n{same_whenever}"),
    )?;
    let unrelated = generated_fn(&program, "unrelated")?;
    ensure(
        !unrelated.contains("= ticket.step") && !unrelated.contains("= stair.step"),
        format!("a field is held for a getter of a class the interface refuses:\n{unrelated}"),
    )?;
    let through_host = generated_fn(&program, "through_host")?;
    ensure(
        through_host.contains("= bag.0.smelt_cells().asked.get();"),
        format!("a member taken from a host class rules the getter's class out:\n{through_host}"),
    )
}

/// Behaviour, against Node: a member read through a union runs the getter of the
/// arm that has one and reads the field of the arm that stores it, at its own place
/// among the operands. The arms are classes, subclasses and an interface, behind an
/// optional and a type parameter too. A getter arm used to answer `undefined`: a
/// panic at a `number`, a wrong value where `undefined` is allowed.
///
/// Type preservation, on the same source: the read keeps the type the arms agree on.
#[test]
fn union_getters() -> TestResult {
    let program = verified_program("union_getters", &[])?;
    for name in ["mixed", "both", "inherited", "three_arms", "chained_both"] {
        let text = generated_fn(&program, name)?;
        ensure(
            text.contains(".__smelt_get_v()") && !text.contains("SmeltUnknown"),
            format!("`{name}` does not read the getter of its arm:\n{text}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a module variable, a static, a local, a field and an
/// element counted by one operand (`f(n, n++, n)`) are read by the operands before
/// it first, in calls, templates, literals and binary operators.
#[test]
fn operand_writes_in_place() -> TestResult {
    verified_program("operand_writes_in_place", &[]).map(drop)
}

/// Behaviour, against Node: a spread tuple and a call that binds something before
/// it answers (`Object.assign(o, p)`) run after the operands before them, and a
/// loop's counted test runs once a turn.
#[test]
fn operand_calls_in_place() -> TestResult {
    verified_program("operand_calls_in_place", &[]).map(drop)
}

/// Rule: a spread takes the properties of its object where it stands, before the
/// literal's later properties are evaluated.
///
/// Behaviour, against Node: records, generic ones, class instances, dictionaries,
/// lists and untyped values, whose properties a later one sets, adds, deletes or
/// replaces; getters, that run in their turn, also for a property that is replaced;
/// spreads in loops, a `try` and an `async` function. A call that stores into nothing
/// leaves the record to be read as the new one is built.
#[test]
fn spread_reads_in_order() -> TestResult {
    verified_program("spread_reads_in_order", &[]).map(drop)
}

/// Behaviour, against Node: a typed literal with a spread among other arguments. What
/// is written before it runs first, and can still change or replace the object spread.
/// A getter that a class declares is no property of the object, and the object a rest
/// pattern made has none.
#[test]
fn spread_takes_its_turn() -> TestResult {
    verified_program("spread_takes_its_turn", &[]).map(drop)
}

/// Behaviour, against Node: `controller.abort()` and `signal.dispatchEvent(event)` run the
/// listeners of the signal before they answer. An operand read before one keeps its value,
/// and what was learnt of a list ends there.
#[test]
fn operand_before_listeners() -> TestResult {
    verified_program("operand_before_listeners", &[]).map(drop)
}

/// Behaviour, against Node: a store under a computed key runs the setter of that name and
/// can cut the list being read; one where there is only a getter throws and runs nothing.
#[test]
fn stores_that_run_a_setter() -> TestResult {
    verified_program("stores_that_run_a_setter", &[]).map(drop)
}
