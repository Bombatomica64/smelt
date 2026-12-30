//! A type is the declaration it comes from, wherever it is used.

use crate::common::{TestResult, ensure, generated_fn};
use crate::verified_program;

/// Behaviour, against Node: values of types this module never imports, through a
/// generic function of another module: interfaces, aliases, generic aliases,
/// classes, enums, unions, the types of nested namespaces, a default export.
///
/// Type preservation, on the same source: each list is a list of the declared
/// type. No value is erased, none has a record type of its own, and the generic
/// function has one body.
#[test]
fn declared_elsewhere() -> TestResult {
    let program = verified_program("declared_elsewhere", &["model.ts", "part.ts"])?;
    let main = generated_fn(&program, "main")?;
    for list in [
        "order: SmeltList<Order>;",
        "line: SmeltList<Line>;",
        "box_: SmeltList<Box_>;",
        "parcel: SmeltList<Parcel>;",
        "sold: SmeltList<Shop_Order>;",
        "low: SmeltList<Shop_Deep_Order>;",
        "on: SmeltList<Entry>;",
        "good: SmeltList<Pair<f64, Pair<JsString, f64>>>;",
        "inner: SmeltList<Pair<JsString, f64>>;",
        "circles: SmeltList<Circle>;",
    ] {
        ensure(
            main.contains(&format!("let {list}")),
            format!("no `let {list}` in:\n{main}"),
        )?;
    }
    ensure(
        !main.contains("SmeltUnknown") && !main.contains("SmeltRecord"),
        format!("a type is not the declared one:\n{main}"),
    )?;
    let bodies = program.matches("fn partition").count();
    ensure(bodies == 1, format!("{bodies} bodies of `partition`"))
}

/// Behaviour, against Node: interfaces declared more than once, in a module, in a
/// namespace, with type parameters, parents and overloads in the later ones; a
/// class and an enum that share their name with a namespace.
///
/// Type preservation, on the same source: each is one struct with the members of
/// all its declarations.
#[test]
fn merged_interfaces() -> TestResult {
    let program = verified_program("merged_interfaces", &["conf.ts"])?;
    for fields in [
        "struct LocalInner {\n    x: f64,\n    y: f64,\n}",
        "struct Shop_OrderInner {\n    n: f64,\n    ok: bool,\n}",
        "struct Shape_OptsInner {\n    w: f64,\n    ok: bool,\n}",
        "struct ConfInner<T> {\n    id: f64,\n    label: ::std::rc::Rc<dyn Fn() -> JsString>,\n    \
         a: T,\n    b: SmeltList<T>,\n    c: Option<JsString>,\n",
    ] {
        ensure(
            program.contains(fields),
            format!("no `{fields}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a callback's parameter of a generic class and of a
/// generic interface of another module, whose arguments are object types without
/// a name; the defaults of their type parameters are other types.
///
/// Type preservation, on the same source: the parameter is the declared type at
/// its own argument, not at the default, and no value is erased.
#[test]
fn anonymous_arguments() -> TestResult {
    let program = verified_program("anonymous_arguments", &["holders.ts"])?;
    let main = generated_fn(&program, "main")?;
    for parameter in [
        "|closure_arg_0: Holder<SmeltRecord",
        "|closure_arg_0: Named<SmeltRecord",
    ] {
        ensure(
            main.contains(parameter),
            format!("no `{parameter}` in:\n{main}"),
        )?;
    }
    let erased = main
        .lines()
        .filter_map(|line| line.trim().strip_prefix("let "))
        .filter_map(|binding| binding.split(" = ").next())
        .find(|declared| declared.contains("SmeltUnknown"));
    ensure(
        erased.is_none(),
        format!("a value is erased: {erased:?}\n{main}"),
    )
}

/// Behaviour, against Node: a handler given to an overloaded callable property of
/// a generic class, which reads and writes the class's own argument. The type of
/// the handler's parameter is not imported, its argument is an object type without
/// a name, and the default of the type parameter is `string`.
///
/// Type preservation, on the same source: the parameter is at the argument, not at
/// the default.
#[test]
fn arguments_of_a_handler() -> TestResult {
    let program = verified_program("arguments_of_a_handler", &["app.ts"])?;
    let main = generated_fn(&program, "main")?;
    let handlers = main.matches("|closure_arg_0: Context<SmeltRecord").count();
    ensure(
        handlers == 3 && !main.contains("Context<JsString>"),
        format!("{handlers} handlers at the argument of `App`:\n{main}"),
    )
}

/// Behaviour, against Node: a namespace declared in several blocks. What each
/// block exports is one namespace; an interface, an enum and a class it does not
/// export are its own, beside one of the same name in another block. A namespace
/// of another module has the same name, and a type of the same name in it.
///
/// Type preservation, on the same source: an exported interface has the members
/// of all blocks, two private ones are two types, and so are those of the two
/// modules.
#[test]
fn namespace_blocks() -> TestResult {
    let program = verified_program("namespace_blocks", &["orders.ts"])?;
    for fields in [
        "{\n    id: f64,\n    first: Shop_1_Line,\n    total: f64,\n    last: Shop_2_Line,\n}",
        "{\n    x: Types_1_Hidden,\n    y: Types_2_Hidden,\n    id: JsString,\n}",
        "struct Types_Deep_Leaf {\n    n: f64,\n    m: f64,\n}",
        "struct Box_OfInner<T> {\n    value: T,\n    tag: JsString,\n    all: SmeltList<T>,\n",
        "{\n    name: JsString,\n    quantity: f64,\n}",
    ] {
        ensure(
            program.contains(fields),
            format!("no `{fields}` in:\n{program}"),
        )?;
    }
    let main = generated_fn(&program, "main")?;
    for typed in [
        "order: Shop_Order;",
        "shown: Types_Shown;",
        "leaf: Types_Deep_Leaf;",
        "box_: Box_Of<f64>;",
        "others: SmeltList<Shop_Order_1>;",
        "named: SmeltJsMap<JsString, Shop_Order_1>;",
    ] {
        ensure(
            main.contains(&format!("let {typed}")),
            format!("no `let {typed}` in:\n{main}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: interfaces, an alias and a namespace declared for the
/// whole program, in `declare global` blocks of several modules and in a file of
/// ambient declarations; one that a module has a type of the same name beside,
/// and members added to types of the TypeScript library that nothing uses.
///
/// Type preservation, on the same source: each is one struct with the members of
/// all its declarations, whichever module writes them.
#[test]
fn global_interfaces() -> TestResult {
    let program = verified_program(
        "global_interfaces",
        &["env.d.ts", "g.ts", "h.ts", "clash.ts"],
    )?;
    for fields in [
        "struct ExtraInner {\n    z: f64,\n    own: Option<Local>,\n    w: Option<JsString>,\n}",
        "struct EnvInner {\n    host: JsString,\n    port: f64,\n}",
        "struct Deep_Leaf {\n    n: f64,\n    m: f64,\n}",
        "struct global_Mine {\n    g: f64,\n}",
        "struct Mine {\n    l: JsString,\n}",
    ] {
        ensure(
            program.contains(fields),
            format!("no `{fields}` in:\n{program}"),
        )?;
    }
    let main = generated_fn(&program, "main")?;
    ensure(
        !main.contains("SmeltUnknown") && !main.contains("SmeltRecord"),
        format!("a type is not the declared one:\n{main}"),
    )
}

/// Behaviour, against Node: classes of one name in two modules, each with a
/// subclass; in two blocks of a namespace; beside a class expression, a local
/// class and a built-in class. `instanceof`, prototypes, constructors, classes as keys and thrown
/// errors tell them apart, and what is printed is the name they share.
///
/// Type preservation, on the same source: narrowing to one of them gives its
/// own type, and a class no other class shares its name with is tagged with
/// the name alone.
#[test]
fn class_identity() -> TestResult {
    let program = verified_program("class_identity", &["a.ts", "b.ts"])?;
    for fields in ["struct Order {\n    name: JsString,", "struct Rush {"] {
        ensure(
            program.contains(fields),
            format!("no `{fields}` in:\n{program}"),
        )?;
    }
    for tag in [
        r#"("Order", "","#,
        r#"("Order\0Order_1", "","#,
        r#"("Rush", "Order","#,
        r#"("Rush\0Rush_1", "Order\0Order_1","#,
        r#"("Map", "","#,
    ] {
        ensure(
            program.contains(tag),
            format!("no class tagged `{tag}` in:\n{program}"),
        )?;
    }
    Ok(())
}

/// Behaviour, against Node: a union alias names a generic interface declared below
/// it without arguments, whose defaults it takes. It was Rust that does not compile.
#[test]
fn an_alias_may_leave_out_the_arguments_of_a_later_interface() -> TestResult {
    verified_program("alias_of_defaulted_interface", &[]).map(drop)
}
