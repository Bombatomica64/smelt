//! Which variables of a program can be enums.

use std::collections::{BTreeMap, BTreeSet};

use smelt_frontend_ts::{FrontendOptions, HirCtx, to_hir_with_options};
use smelt_hir::{FileId, Type, TypeId};
use smelt_ts_types::{SourceInput, analyze};

use super::settle_literal_variants;
use crate::testing::fail;
use crate::{LocalKind, Mir, lower_hir, opt};

/// What every program starts with.
const MODE: &str = "type Mode = 'fast' | 'slow';\n";

/// `body` after [`MODE`], lowered with the checker's facts and optimized.
fn program(body: &str) -> Mir {
    const PATH: &str = "src/main.ts";
    let source = format!("{MODE}{body}");
    // Lowering knows a function of the module itself by where its file is.
    let location = std::path::absolute(PATH).unwrap_or_else(|error| fail(error.to_string()));
    let input = SourceInput::new(PATH, source.as_str()).located_at(location.display().to_string());
    let facts = analyze(vec![input]).unwrap_or_else(|error| fail(error.to_string()));
    let mut ctx = HirCtx::new();
    let options = FrontendOptions {
        ts_facts: Some(&facts),
        ..FrontendOptions::default()
    };
    let lowered = to_hir_with_options(&source, FileId(0), PATH, &mut ctx, options);
    assert!(lowered.is_ok(), "HIR: {lowered:?}");
    let mut mir = lower_hir(&ctx.krate).unwrap_or_else(|errors| fail(format!("MIR: {errors:?}")));
    opt::optimize(&mut mir);
    mir
}

/// `ty` with each enum as its texts put together with a `|`, and the parts of any other
/// type between brackets.
fn spelled(mir: &Mir, ty: TypeId) -> String {
    let Some(kind) = mir.types.get(ty) else {
        return "?".to_owned();
    };
    if let Type::Optional(inner, _) = kind {
        return spelled(mir, *inner);
    }
    if let Type::Variants(union) = kind {
        let index = usize::try_from(*union).unwrap_or(usize::MAX);
        return mir
            .variants
            .get(index)
            .map_or_default(|own| own.texts().join("|"));
    }
    if *kind == Type::String {
        return "string".to_owned();
    }
    let listed = |parts: &mut dyn Iterator<Item = TypeId>| {
        let names: Vec<_> = parts.map(|part| spelled(mir, part)).collect();
        names.join(", ")
    };
    if let Type::Function(function) = kind {
        let takes = listed(&mut function.params.iter().copied());
        return format!("({takes}) => {}", spelled(mir, function.return_ty));
    }
    format!("[{}]", listed(&mut kind.children()))
}

/// `mir` with its literal unions as enums.
fn settled(mir: &Mir) -> Mir {
    let mut copy = mir.clone();
    settle_literal_variants(&mut copy);
    let errors = crate::validate(&copy);
    assert!(errors.is_empty(), "{errors:?}");
    copy
}

/// The types of every variable and function named `name`, as [`spelled`] has them.
fn answers(program: &Mir, name: &str) -> Vec<String> {
    let mir = settled(program);
    let mut found = Vec::new();
    for body in mir.bodies() {
        for local in body.locals {
            let (LocalKind::UserBinding(symbol)
            | LocalKind::Param {
                symbol: Some(symbol),
            }) = local.kind
            else {
                continue;
            };
            if mir.symbols.get(symbol) == Some(name) {
                found.push(spelled(&mir, local.ty));
            }
        }
    }
    for function in &mir.functions {
        if mir.symbols.get(function.name) == Some(name) {
            found.push(spelled(&mir, function.return_ty));
        }
    }
    found
}

/// Asserts that every variable `name` of `source` has the enum `expected`.
fn check(source: &str, name: &str, expected: &str) {
    let found = answers(&program(source), name);
    assert!(!found.is_empty(), "no `{name}` in\n{source}");
    for answer in found {
        assert_eq!(answer, expected, "`{name}` in\n{source}");
    }
}

#[test]
fn texts_of_the_union_make_an_enum() {
    let source = "export function f(n: number): void {
  let mode: Mode = 'fast';
  if (n > 1) mode = 'slow';
  console.log(mode, n);
}
";
    check(source, "mode", "fast|slow");
    // The same with a value from elsewhere, at each way one can come in.
    for (from, to) in [
        ("'slow';", "String(n) as Mode;"),
        ("'slow';", "JSON.parse('\"other\"');"),
        ("'slow';", "('sl' + 'ow') as Mode;"),
        ("'slow';", "(n as unknown) as Mode;"),
    ] {
        assert!(source.contains(from), "{from}");
        check(&source.replace(from, to), "mode", "string");
    }
}

#[test]
fn a_variable_declared_a_string_stays_one() {
    check(
        "export function f(mode: Mode): void { let text: string = mode; if (mode === 'fast') text = 'other'; console.log(text); }\n",
        "text",
        "string",
    );
    check(
        "export function f(n: number): void { const text = n > 1 ? 'fast' : 'slow'; console.log(text, text); }\n",
        "text",
        "string",
    );
}

#[test]
fn a_caller_outside_the_program_gives_the_enum() {
    let source = "export function f(mode: Mode): Mode { return mode; }\n";
    check(source, "mode", "fast|slow");
    check(source, "f", "fast|slow");
    // A call in the program that hands on any text.
    let cast = format!("{source}export function g(text: string): void {{ f(text as Mode); }}\n");
    check(&cast, "mode", "string");
    check(&cast, "f", "string");
}

#[test]
fn a_function_called_as_a_value_is_given_any_text() {
    check(
        "function show(mode: Mode): void { console.log(mode, 1); }
export function all(modes: any[]): void { modes.forEach(show); }
",
        "mode",
        "string",
    );
}

#[test]
fn an_absent_value_stands_beside_the_enum() {
    check(
        "export function f(n: number): void {
  let mode: Mode | null = null;
  if (n > 1) mode = 'slow';
  console.log(mode, n);
}
",
        "mode",
        "fast|slow",
    );
}

#[test]
fn a_smaller_union_goes_into_a_larger_one() {
    let source = "type Any = 'fast' | 'slow' | 'off';
export function f(mode: Mode, n: number): void {
  let wide: Any = mode;
  if (n > 1) wide = 'off';
  console.log(wide, n);
}
";
    check(source, "mode", "fast|slow");
    check(source, "wide", "fast|off|slow");
}

/// Two aliases of one union are one enum, named by the first of them.
#[test]
fn a_union_is_named_by_an_alias() {
    let mir = program(
        "type Also = 'slow' | 'fast';
export function f(mode: Mode, also: Also): boolean { return mode === also; }
",
    );
    assert_eq!(answers(&mir, "mode"), answers(&mir, "also"));
    let names: Vec<_> = settled(&mir)
        .variants
        .into_iter()
        .map(|own| own.name)
        .collect();
    assert_eq!(names, [Some("Also".to_owned())]);
}

/// Any text may come in, and one that passed the tests is one of the union.
#[test]
fn a_tested_text_goes_into_the_enum() {
    let source = "export function f(given: string, n: number): void {
  let mode: Mode = 'fast';
  if (given === 'fast' || given === 'slow') mode = given;
  console.log(mode, n);
}
";
    check(source, "mode", "fast|slow");
    check(source, "given", "string");
    let stored = "if (given === 'fast' || given === 'slow') mode = given;";
    for (step, expected) in [
        ("if (given !== 'slow') return; mode = given;", "fast|slow"),
        (
            "if (given !== 'fast' && given !== 'slow') throw new Error(given); mode = given;",
            "fast|slow",
        ),
        (
            "switch (given) { case 'fast': case 'slow': mode = given; }",
            "fast|slow",
        ),
        // A text the union does not have.
        (
            "if (given === 'fast' || given === 'other') mode = given as Mode;",
            "string",
        ),
        // Written after the test.
        (
            "if (given === 'slow') { given = String(n); mode = given as Mode; }",
            "string",
        ),
        // One way to the store has no test.
        (
            "if (given === 'slow' || n > 1) mode = given as Mode;",
            "string",
        ),
        (
            "if (given === 'slow') console.log(n); mode = given as Mode;",
            "string",
        ),
        (
            "switch (given) { case 'fast': console.log(n); default: mode = given as Mode; }",
            "string",
        ),
        // A closure writes it between the test and the store.
        (
            "const other = (): void => { given = String(n); }; if (given === 'slow') { other(); mode = given; }",
            "string",
        ),
    ] {
        check(&source.replace(stored, step), "mode", expected);
    }
}

/// `const` without a type, of a value a test narrowed.
#[test]
fn a_tested_variable_hands_on_its_union() {
    check(
        "export function g(mode: Mode): void { let kept = mode; if (mode === 'fast') kept = mode; console.log(kept, 1); }
",
        "kept",
        "fast|slow",
    );
}

/// A generic function that makes a value of its parameter's type by a cast.
#[test]
fn a_generic_body_can_bring_another_text() {
    let source =
        "function pick<T>(value: unknown, or: T): T { return value === 1 ? or : value as T; }
export function f(mode: Mode, given: unknown): void {
  const mine: Mode = pick(given, mode);
  console.log(mine, 1);
}
";
    check(source, "mine", "string");
}

/// A captured variable is one variable: a closure that stores any text there makes it a
/// string on both sides.
#[test]
fn a_captured_variable_has_one_type() {
    let source = "export function f(n: number): void {
  let mode: Mode = 'fast';
  const change = (): void => { mode = 'slow'; };
  change();
  console.log(mode, n);
}
";
    check(source, "mode", "fast|slow");
    let cast = source.replace("mode = 'slow'", "mode = String(n) as Mode");
    check(&cast, "mode", "string");
}

/// A value of texts written in the program, stored in a variable of a union.
#[test]
fn written_texts_have_the_union_they_go_to() {
    let source = "export function f(n: number): void {
  const picked = n > 1 ? 'fast' : 'slow';
  let mode: Mode = picked;
  if (n > 2) mode = 'fast';
  console.log(picked, mode);
}
";
    check(source, "picked", "fast|slow");
    // The other way round, its texts are given to a string.
    check(
        &source.replace("mode: Mode", "mode: string"),
        "picked",
        "string",
    );
}

/// `a ?? b` is one of its two values.
#[test]
fn a_fallback_goes_into_the_enum() {
    let source = "export function f(given: Mode | undefined, text: string): void {
  let mode: Mode = given ?? 'slow';
  if (text === 'x') mode = 'fast';
  console.log(mode, text);
}
";
    check(source, "mode", "fast|slow");
    check(&source.replace("'slow'", "text as Mode"), "mode", "string");
}

/// A list that a generic function gives back is the list it was given, under another
/// name.
#[test]
fn a_list_has_one_type_under_each_of_its_names() {
    let source = |text: &str| {
        format!(
            "function same<T>(list: T[]): T[] {{ return list; }}
export function f(v: string): void {{
  const modes: Mode[] = ['fast'];
  const other = same(modes);
  other.push({text});
  const first = modes[0];
  console.log(first, other);
}}
"
        )
    };
    check(&source("'slow'"), "first", "fast|slow");
    check(&source("v as Mode"), "first", "string");
}

/// What a callback of no type gives can be any text.
#[test]
fn a_list_made_by_a_callback_of_no_type_has_any_text() {
    let source = |callback: &str| {
        format!(
            "export function f(words: string[], turn: any): void {{
  const modes: Mode[] = words.map<Mode>({callback});
  const first = modes[0];
  console.log(first);
}}
"
        )
    };
    check(&source("() => 'fast'"), "first", "fast|slow");
    check(&source("turn"), "first", "string");
}

/// The type of the property `name` of each record that `source` declares it in, as
/// [`spelled`] has it.
fn property_enums(source: &str, name: &str) -> Vec<String> {
    let mir = settled(&program(source));
    let classes = mir.classes.iter().map(|own| &own.fields);
    let interfaces = mir.interfaces.iter().map(|own| &own.fields);
    let fields = classes.chain(interfaces).flatten();
    let named = fields.filter(|field| mir.symbols.get(field.name) == Some(name));
    named.map(|field| spelled(&mir, field.ty)).collect()
}

/// A `mode` of a record, and what each way to write it makes of it.
#[test]
fn a_property_is_an_enum_when_every_write_fits() {
    let car = "interface Car { mode: Mode; n: number }
export function make(mode: Mode): Car { return { mode, n: 1 }; }
export function turn(car: Car): Car { car.mode = 'slow'; return { ...car, mode: 'fast' }; }
";
    assert_eq!(property_enums(car, "mode"), ["fast|slow"]);
    for write in [
        "export function f(car: Car, v: string): void { car.mode = v as Mode; }",
        "export function f(car: Car, k: 'mode', v: string): void { car[k] = v as Mode; }",
        "export function f(v: string): Car { return { mode: v as Mode, n: 1 }; }",
        "export function f(car: Car, v: string): Car { return { ...car, mode: v as Mode }; }",
    ] {
        let source = format!("{car}{write}");
        let found = property_enums(&source, "mode");
        assert!(!found.is_empty(), "no `mode` in\n{source}");
        assert!(
            found.iter().all(|own| own == "string"),
            "{found:?} in\n{source}"
        );
    }
}

/// What another record that the object goes to declares.
#[test]
fn a_property_that_another_record_has_as_text_is_text() {
    let source = "interface Car { mode: Mode; n: number }
interface Named { n: number }
interface Any { mode: string }
export function g(it: Any): void { it.mode = 'other'; }
export function f(car: Car, named: Named): void { console.log(car, named); }
export function h(car: Car, named: Named): void { ";
    let found = |body: &str| property_enums(&format!("{source}{body} }}"), "mode");
    assert_eq!(found(""), ["fast|slow", "string"]);
    assert_eq!(found("f(car, car);"), ["fast|slow", "string"]);
    assert_eq!(found("g(car);"), ["string"; 2]);
    // As one that does not say it has a `mode`, on the way.
    for on_the_way in ["named as unknown as Any", "named as Named & Any"] {
        let own = found(&format!("f(car, car); g({on_the_way});"));
        assert!(own.iter().all(|ty| ty == "string"), "{on_the_way}: {own:?}");
    }
}

/// Two records of one shape are two names of one object, and the arms of a union are
/// told apart by one property: each has all the texts.
#[test]
fn properties_that_are_one_variable_are_one_enum() {
    let shapes = "interface Circle { kind: 'circle'; r: number }
interface Square { kind: 'square'; side: number }
export function name(shape: Circle | Square): string { return shape.kind; }
";
    assert_eq!(property_enums(shapes, "kind"), ["circle|square"; 2]);
    let twins = "interface A { mode: 'fast'; n: number }
interface B { mode: Mode; n: number }
export function f(a: A): B { return a; }
";
    assert_eq!(property_enums(twins, "mode"), ["fast|slow"; 2]);
}

/// What a generic function answers is an enum only where it is what it was given.
#[test]
fn a_generic_function_brings_in_any_text_by_a_cast() {
    let of = |body: &str| {
        format!(
            "function pass<T>(value: T, other: unknown): T {{ {body} }}
export function f(mode: Mode, other: unknown): void {{
  const text: Mode = pass<Mode>(mode, other);
  console.log(text, text, mode);
}}
"
        )
    };
    check(
        &of("console.log(other); return value;"),
        "text",
        "fast|slow",
    );
    for body in [
        "console.log(value); return other as T;",
        "return other === 1 ? value : JSON.parse(String(other)) as T;",
    ] {
        check(&of(body), "text", "string");
    }
}

/// A property read behind `?.` holds the texts of the property.
#[test]
fn a_property_of_an_object_that_may_be_absent_is_followed() {
    let source = "interface Options { mode?: Mode; n: number }
function show(options?: Options): void {
  const picked = options?.mode ?? 'slow';
  console.log(picked, options?.n);
}
export function f(mode: Mode): void { show({ mode, n: 1 }); show(); }
";
    check(source, "picked", "fast|slow");
    let cast = "export function g(text: string): void { show({ mode: text as Mode, n: 1 }); }";
    check(&format!("{source}{cast}"), "picked", "string");
}

/// Code that does not name the class it constructs gives it anything.
#[test]
fn a_class_constructed_by_another_name_is_given_any_text() {
    let class = "class Car { constructor(given: Mode) { console.log(given, 1); } }
export function f(mode: Mode): Car { return new Car(mode); }
";
    check(class, "given", "fast|slow");
    let value = "export function g(): any { return Car; }";
    check(&format!("{class}{value}"), "given", "string");
    let own = "static make(text: string): Car { return new this(text as Mode); } constructor(";
    check(&class.replace("constructor(", own), "given", "string");
}

/// `super(..)` gives each parameter its own argument, and the instance to none.
#[test]
fn a_base_constructor_is_given_the_arguments_of_super() {
    let source = |second: &str| {
        format!(
            "class Car {{ constructor(first: Mode, given: Mode) {{ console.log(first, given); }} }}
class Bus extends Car {{ constructor(v: string) {{ super('fast', {second}); console.log(v); }} }}
export function f(v: string): Car {{ return new Bus(v); }}
"
        )
    };
    check(&source("'slow'"), "given", "fast|slow");
    check(&source("v as Mode"), "given", "string");
    check(&source("v as Mode"), "first", "fast|slow");
}

/// What a constructor is given and what it leaves unset.
#[test]
fn a_property_a_constructor_sets_is_an_enum() {
    let found = |rest: &str| {
        let class = "class Car { constructor(public mode: Mode) {} }
export function f(mode: Mode): void { const car = new Car(mode); console.log(car.mode, car); }
";
        property_enums(&format!("{class}{rest}"), "mode")
    };
    assert_eq!(found(""), ["fast|slow"]);
    let cast = "export function g(v: string): Car { return new Car(v as Mode); }";
    assert_eq!(found(cast), ["string"]);
    let base = "class Bus extends Car { constructor(v: string) { super(v as Mode); } }
export function g(v: string): Car { return new Bus(v); }";
    assert_eq!(found(base), ["string"]);
    let fits = "class Bus extends Car { constructor() { super('slow'); } }
export function g(): Car { return new Bus(); }";
    assert_eq!(found(fits), ["fast|slow"]);
    // Constructed by code that does not know which class it is.
    let value = "export function g(): any { return Car; }";
    assert_eq!(found(value), ["string"]);
    let unset = "class Car { mode!: Mode; n = 1; }
export function f(): void { const car = new Car(); console.log(car.mode); car.mode = 'slow'; }
";
    assert_eq!(property_enums(unset, "mode"), ["string"]);
    // Each write is checked first, those of the constructor too.
    let frozen = "class Car { mode: Mode = 'slow'; }
export function f(): void { const car = Object.freeze(new Car()); console.log(car.mode, car); }
";
    assert_eq!(property_enums(frozen, "mode"), ["fast|slow"]);
}

/// The other objects of a union never have a property that they do not declare, so they
/// bring nothing in: not where the objects are told apart, and not where one goes in.
#[test]
fn the_objects_of_a_union_keep_their_own_properties() {
    let events = "interface Paid { kind: 'paid'; mode: Mode }
interface Sent { kind: 'sent'; to: string }
interface Lost { kind: 'lost'; mode?: Mode }
type Event = Paid | Sent | Lost;
export function f(event: Event): string {
  if (event.kind === 'sent') return event.to;
  return event.kind === 'paid' ? event.mode : (event.mode ?? '-');
}
export function g(to: string): Event[] { return [{ kind: 'paid', mode: 'fast' }, { kind: 'sent', to }]; }
";
    assert_eq!(property_enums(events, "mode"), ["fast|slow", "fast|slow"]);
    assert_eq!(property_enums(events, "kind"), ["lost|paid|sent"; 3]);
    let shapes = "class Base { constructor(public n: number) {} }
class Car extends Base { constructor(public mode: Mode) { super(1); } }
class Dot { constructor(public size: string) {} }
export function f(shape: Car | Dot): string { return shape instanceof Car ? shape.mode : shape.size; }
export function g(base: Base): string { return base instanceof Car ? base.mode : '-'; }
export function all(): Base[] { return [new Car('fast'), new Base(2)]; }
export function more(): (Car | Dot)[] { return [new Car('slow'), new Dot('x')]; }
";
    assert_eq!(property_enums(shapes, "mode"), ["fast|slow"]);
    // A base constructor that hands on the object shows it before `mode` is set.
    for (base, expected) in [
        ("this.n = n;", "fast|slow"),
        ("this.n = n; look(this);", "string"),
    ] {
        let source = format!(
            "class Base {{ n: number; constructor(n: number) {{ {base} }} }}
class Car extends Base {{ constructor(public mode: Mode) {{ super(1); }} }}
export function look(base: Base): string {{ return base instanceof Car ? base.mode : '-'; }}
export function make(): Base {{ return new Car('fast'); }}
"
        );
        assert_eq!(property_enums(&source, "mode"), [expected], "with `{base}`");
    }
}

/// The rewrite asks what a call takes at its type arguments. A type that nothing holds
/// is no type of the program, where each union would be written as an enum.
#[test]
fn a_type_that_is_only_asked_about_is_not_kept() {
    let before = program(
        "function kind<T>(one: T | string, mode: Mode): string { return mode === 'fast' ? typeof one : mode; }
export function all<R>(held: R[]): string { let found = ''; for (const one of held) found += kind(one, 'slow') + kind<R[]>('a', 'fast'); return found; }
",
    );
    let mir = settled(&before);
    let mut copy = mir.clone();
    let named = copy.named_types();
    let unnamed = |all: &Mir| -> Vec<String> {
        let kinds = all.types.all().iter().zip(0_u32..);
        kinds
            .skip(before.types.all().len())
            .filter(|(kind, id)| matches!(kind, Type::Union(_)) && !named.contains(&TypeId(*id)))
            .map(|(_, id)| spelled(all, TypeId(id)))
            .collect()
    };
    assert_eq!(unnamed(&mir), Vec::<String>::new());
}

/// The type arguments of a class do not matter for what its objects are told apart by.
#[test]
fn the_objects_of_a_generic_class_keep_their_own_properties() {
    let source = |narrowed: &str| {
        format!(
            "class Crate<T> {{ constructor(public held: T, public mode: Mode) {{}} }}
class Dot {{ constructor(public size: string) {{}} }}
export function f(one: Crate<number> | Dot): string {{ return one instanceof Crate ? one.mode : one.size; }}
export function g<T>(one: Crate<T> | {narrowed}): string {{ return one instanceof Crate ? one.mode : '-'; }}
export function h(): string {{ return f(new Crate(1, 'fast')) + g(new Crate('a', 'slow')) + f(new Dot('x')); }}
"
        )
    };
    assert_eq!(property_enums(&source("Dot"), "mode"), ["fast|slow"]);
    // A value of `T` can be any object, a `Crate` that something else made too.
    assert_eq!(property_enums(&source("T"), "mode"), ["string"]);
}

/// An object that has all the other type asks for can be taken as it.
#[test]
fn an_object_of_a_union_that_fits_another_brings_its_text() {
    let source = "interface Wide { mode: string; n: number }
interface Slim { mode: Mode }
export function f(v: Wide | Slim): Slim { return v as Slim; }
";
    assert_eq!(property_enums(source, "mode"), ["string", "string"]);
}

/// All that a value from outside has in it can hold any text, however deep.
#[test]
fn a_record_from_outside_has_any_text() {
    let source = "interface Job { mode: Mode; n: number }
interface Batch { first: Job; rest: Job[] }
function shown(job: Job): string { return job.mode === 'fast' ? 'f' + job.n : 's'; }
export function f(text: string): void { console.log(shown(JOB)); }
";
    let found = |job: &str| property_enums(&source.replace("JOB", job), "mode");
    assert_eq!(found("{ mode: 'slow', n: 1 }"), ["fast|slow"]);
    assert_eq!(found("JSON.parse(text) as Job"), ["string"]);
    assert_eq!(found("(JSON.parse(text) as Batch).first"), ["string"]);
    // Nothing reads what is in it.
    let kept = "interface Job { mode: Mode; n: number }
export function f(text: string): void { const all = JSON.parse(text) as (Job | null)[]; console.log(all); }
";
    assert_eq!(property_enums(kept, "mode"), ["string"]);
}

/// A list can be an item of itself, as far as the places tell.
#[test]
fn a_place_that_is_a_part_of_itself_is_walked_once() {
    let source = "export function deep(items: number[][], mode: Mode): number[][] {
  let all = items;
  all = items[0] as unknown as number[][];
  while (mode === 'fast') all = all[0] as any;
  return all;
}
export function wrap<T>(items: T[], n: number): T[] {
  return n > 0 ? wrap([items], n - 1)[0] : items;
}
";
    check(source, "mode", "fast|slow");
}

#[test]
fn methods_that_other_classes_override_keep_their_unions() {
    let source = "abstract class Shape {
  abstract kind(key: Mode): Mode;
  both(own: Mode): Mode[] { return [this.kind(own)]; }
}
class Square extends Shape { kind(key: Mode): Mode { return key === 'fast' ? 'slow' : 'fast'; } }
export function f(): void { const all = new Square().both('fast'); console.log(all); }
";
    check(source, "key", "fast|slow");
    check(source, "kind", "fast|slow");
    check(source, "all", "[fast|slow]");
    // What a method gives says nothing of what it is given: code outside may call it.
    let outside = "export class Named { list(word: string): Mode[] { return ['fast']; } }
export class Other extends Named { list(word: string): Mode[] { return ['slow']; } }
export function f(named: Named): void { console.log(named.list('fast')); }
";
    check(outside, "word", "string");
    // A method runs where the one it overrides is called.
    let overridden = |text: &str| {
        format!(
            "class Plain {{ constructor(public word: string) {{}} pick(): Mode {{ return 'fast'; }} }}
class Other extends Plain {{ pick(): Mode {{ return {text}; }} }}
export function f(n: number, word: string): void {{
  const one: Plain = n > 1 ? new Plain(word) : new Other(word);
  const first = one.pick();
  console.log(first);
}}
"
        )
    };
    check(&overridden("'slow'"), "first", "fast|slow");
    check(&overridden("this.word as Mode"), "first", "string");
}

/// Where a definition of `variants.json` takes its text from; `None` is elsewhere.
type Source = Option<Named>;

/// A variable, or texts.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Named {
    /// The variable of this name.
    Variable(String),
    /// A text.
    Made(Shape),
}

/// A text of `variants.json`.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    /// One written in the program.
    Text(String),
    /// One from elsewhere that a test found to be one of these.
    Tested(Vec<String>),
}

/// A case of `variants.json`.
#[derive(serde::Deserialize)]
struct Case {
    /// Its name.
    name: String,
    /// The union of each variable; `a.mode` is a property of a record of its own and
    /// `x[]` what the list `x` holds.
    unions: BTreeMap<String, Vec<String>>,
    /// What each assignment of its program stores.
    definitions: Vec<(String, Source)>,
    /// The records an object goes between, or the lists that are one list. A record that
    /// has no `mode` in `unions` does not declare it.
    #[serde(default)]
    views: Vec<(String, String)>,
    /// The variable asked about.
    asked: String,
    /// `variants` or `text`.
    answer: String,
}

/// The file `variants.json`.
#[derive(serde::Deserialize)]
struct Cases {
    /// Its cases.
    cases: Vec<Case>,
}

/// The program of `case`. Its assignments run in any order: each is under a test of its
/// own in a loop.
fn written(case: &Case) -> String {
    let mut before = String::new();
    let mut lines = String::new();
    for (name, texts) in &case.unions {
        let union = format!("'{}'", texts.join("' | '"));
        if let Some(list) = name.strip_suffix("[]") {
            lines.extend([format!("  let {list}: ({union})[] = [];\n")]);
        } else if let Some((record, field)) = name.split_once('.') {
            before.extend([format!(
                "interface R{record} {{ {field}?: {union}; {record}?: number; n?: number }}\n"
            )]);
            lines.extend([format!(
                "  const {record}: R{record} = {{ {record}: n }};\n"
            )]);
        } else {
            lines.extend([format!("  let {name}: {union} | undefined;\n")]);
        }
    }
    let viewed = case.views.iter().flat_map(|(from, to)| [from, to]);
    let silent: BTreeSet<_> = viewed
        .filter(|name| !name.ends_with("[]") && !case.unions.contains_key(&format!("{name}.mode")))
        .collect();
    for record in silent {
        before.extend([format!(
            "interface R{record} {{ {record}?: number; n?: number }}\n"
        )]);
        lines.extend([format!(
            "  const {record}: R{record} = {{ {record}: n }};\n"
        )]);
    }
    for (from, to) in &case.views {
        if let (Some(source), Some(target)) = (from.strip_suffix("[]"), to.strip_suffix("[]")) {
            lines.extend([format!("  {target} = {source};\n")]);
            continue;
        }
        lines.extend([format!(
            "  const {from}_{to} = {from} as R{to}; console.log({from}_{to});\n"
        )]);
    }
    lines += "  for (const next of order) {\n";
    for (index, (name, source)) in case.definitions.iter().enumerate() {
        let own = case.unions.get(name).map_or(&[][..], Vec::as_slice);
        // The checker takes a text of the union as it is.
        let cast = |texts: &[String]| {
            let fits = texts.iter().all(|text| own.contains(text));
            let asserted = format!(" as '{}'", own.join("' | '"));
            if fits { String::new() } else { asserted }
        };
        let any = ["any".to_owned()];
        let (test, text) = match source {
            None => (String::new(), format!("given{}", cast(&any))),
            Some(Named::Variable(read)) => {
                let texts = case.unions.get(read).map_or(&any[..], Vec::as_slice);
                (
                    String::new(),
                    format!("{}{}", read.replace("[]", "[0]!"), cast(texts)),
                )
            }
            Some(Named::Made(Shape::Text(text))) => {
                let asserted = cast(std::slice::from_ref(text));
                let widened = if asserted.is_empty() {
                    ""
                } else {
                    " as string"
                };
                (String::new(), format!("'{text}'{widened}{asserted}"))
            }
            Some(Named::Made(Shape::Tested(texts))) => (
                format!("if (given === '{}') ", texts.join("' || given === '")),
                format!("given{}", cast(texts)),
            ),
        };
        let stored = name.strip_suffix("[]").map_or_else(
            || format!("{name} = {text}"),
            |list| format!("{list}.push({text})"),
        );
        lines.extend([format!("    if (next === {index}) {test}{stored};\n")]);
    }
    let names: Vec<_> = case
        .unions
        .keys()
        .map(|name| name.trim_end_matches("[]"))
        .collect();
    format!(
        "{before}export function f(given: string, n: number, order: number[]): void {{
{lines}  }}
  console.log({}, n);
}}
",
        names.join(", ")
    )
}

/// What the tests of `T[K]` start with: a generic reader, and two records with an `id` each.
const COLUMN: &str = "interface Sale { id: number; name: string; qty: number }
interface Town { name: string; id: string; people: number }
function column<T, K extends keyof T>(rows: T[], key: K): T[K][] { return rows.map((row) => row[key]); }
";

/// The types of the parameter `key` in the bodies of `body` after [`COLUMN`], each once.
fn column_keys(body: &str) -> BTreeSet<String> {
    answers(&program(&format!("{COLUMN}{body}")), "key")
        .into_iter()
        .collect()
}

/// A body made for one type of record has its own names, though all are written at one
/// place of the source.
#[test]
fn each_body_of_a_generic_function_has_its_own_names() {
    let found = column_keys(
        "export function f(sales: Sale[], towns: Town[]): void {
  console.log(column(sales, 'qty'), column(sales, 'name'), column(towns, 'name'), column(towns, 'people'));
}",
    );
    for names in ["id|qty", "name", "id|name", "people"] {
        assert!(found.contains(names), "no key is `{names}`: {found:?}");
    }
}

/// A list of names is a list of their enum.
#[test]
fn a_list_of_keys_is_one_of_an_enum() {
    check(
        "export function f(row: { id: number; name: string }): void {
  const keys: (keyof typeof row)[] = ['id', 'name'];
  for (const key of keys) console.log(row[key]);
}",
        "keys",
        "[id|name]",
    );
}

/// How many calls of a body of the function `name` there are in `mir`: of those whose last
/// parameter is an enum, and of the others.
fn calls_by_key(mir: &Mir, name: &str) -> (usize, usize) {
    let settled = settled(mir);
    let (mut typed, mut other) = (0, 0);
    for block in settled.bodies().flat_map(|body| body.blocks) {
        let Some(crate::Terminator::Call {
            callee: crate::Callee::Static(function, _),
            ..
        }) = &block.terminator
        else {
            continue;
        };
        let Some(called) = settled.function(*function) else {
            continue;
        };
        let is_named = settled
            .symbols
            .get(called.name)
            .is_some_and(|own| own.starts_with(name));
        if !is_named {
            continue;
        }
        let key = called
            .params
            .last()
            .and_then(|key| called.locals.get(key.index()));
        if key.is_some_and(|own| matches!(settled.types.get(own.ty), Some(Type::Variants(_)))) {
            typed += 1;
        } else {
            other += 1;
        }
    }
    (typed, other)
}

/// How many calls there are in `mir` of a function whose name starts with `name`.
fn calls_of(mir: &Mir, name: &str) -> usize {
    let called = mir.bodies().flat_map(|body| body.blocks).filter(|block| {
        let Some(crate::Terminator::Call {
            callee: crate::Callee::Static(function, _),
            ..
        }) = &block.terminator
        else {
            return false;
        };
        let own = mir.function(*function);
        own.and_then(|own| mir.symbols.get(own.name))
            .is_some_and(|own| own.starts_with(name))
    });
    called.count()
}

/// A key that may be any text is tested at the call: the typed body keeps its enum, and a
/// text that names no field of the type goes to the other one. A key that is shown to be a
/// name is not tested.
#[test]
fn a_key_from_outside_is_tested_at_the_call() {
    let named = program(&format!(
        "{COLUMN}export function f(sales: Sale[], all: boolean): void {{
  const key = all ? 'id' : 'qty';
  console.log(column(sales, key));
}}"
    ));
    assert_eq!(calls_by_key(&named, "column"), (1, 0));
    let outside = program(&format!(
        "{COLUMN}export function f(sales: Sale[], text: string): void {{
  console.log(column(sales, 'id'), column(sales, JSON.parse(text) as 'qty'));
}}"
    ));
    assert_eq!(calls_by_key(&outside, "column"), (2, 1));
    // The second call ends the block that the first one goes on to.
    let in_a_row = program(&format!(
        "{COLUMN}export function f(sales: Sale[], text: string): void {{
  const key = JSON.parse(text) as 'qty';
  console.log(column(sales, key), column(sales, key));
}}"
    ));
    assert_eq!(calls_by_key(&in_a_row, "column"), (2, 2));
}

/// A callback that takes a name gets it from the body, so the call is not tested.
#[test]
fn a_callback_that_takes_a_key_is_not_tested() {
    let found = program(
        "interface Sale { id: number; qty: number }
function each<T, K extends keyof T>(row: T, key: K, use: (value: T[K], key: K) => string): string { return use(row[key], key); }
export function f(sale: Sale): void { console.log(each(sale, 'id', (value, key) => key + value)); }",
    );
    assert_eq!(calls_of(&found, "each_at"), 1);
    assert_eq!(calls_of(&found, "each"), 1);
}

/// The shared cases of `proofs/cases/variants.json`, which `AnTT` runs on the model that
/// `proofs/src/Variants.antt` proves.
#[test]
fn the_enums_are_those_of_the_shared_cases() {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/variants.json"
    ));
    let file: Cases = serde_json::from_str(text).unwrap_or_else(|error| fail(error.to_string()));
    for case in &file.cases {
        let source = written(case);
        let found = if let Some((record, field)) = case.asked.split_once('.') {
            let records = case.unions.keys().filter_map(|name| name.split_once('.'));
            let at = records.into_iter().position(|(own, _)| own == record);
            let mut all = property_enums(&source, field);
            vec![all.swap_remove(at.unwrap_or_default())]
        } else {
            answers(&program(&source), case.asked.trim_end_matches("[]"))
        };
        let union = case.unions.get(&case.asked).map(|union| union.join("|"));
        let own = match case.answer.as_str() {
            "variants" => union.unwrap_or_default(),
            _ => "string".to_owned(),
        };
        let expected = if case.asked.ends_with("[]") {
            format!("[{own}]")
        } else {
            own
        };
        assert_eq!(found, [expected], "{}:\n{source}", case.name);
    }
}
