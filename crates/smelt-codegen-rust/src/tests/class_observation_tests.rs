//! Which classes `crate::class_identity` tags, one observation at a time.

use super::*;
use crate::class_identity::identity_classes;

/// The classes tagged in a program where `Sub` extends `Base` and `Other`
/// stands alone, and nothing but `body` stores or observes either.
fn tagged_in(body: &str) -> Vec<String> {
    let program = format!(
        r"
class Base {{ constructor(readonly n: number) {{}} }}
class Sub extends Base {{}}
class Other {{ constructor(readonly n: number) {{}} }}
class Box<T> {{ constructor(readonly value: T) {{}} }}
{body}
"
    );
    let mut ctx = HirCtx::new();
    assert!(to_hir(&program, FileId(0), &mut ctx).is_ok(), "HIR: {body}");
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering: {body}");
    };
    smelt_mir::opt::optimize(&mut mir);
    let mut names: Vec<String> = identity_classes(&mir)
        .into_iter()
        .map(|symbol| mir.symbols.get(symbol).unwrap_or("?").to_owned())
        .collect();
    names.sort();
    names
}

/// Each way to observe the class of a value held at `Base`.
#[test]
fn an_observed_base_slot_carries_the_class() {
    for body in [
        "function f(b: Base): void { console.log(b); }",
        "function f(b: Base): void { console.log('at', [b]); }",
        "function f(b: Base): void { console.log({ held: b }); }",
        "function f(b: Map<string, Base>): void { console.log(b); }",
        "function f(b: Box<Base>): void { console.log(b); }",
        "function f(b: Base | undefined): void { console.log(b); }",
        "function f(b: unknown): void { console.log(b); }",
        "function f<T>(b: T): void { console.log(b); }",
        "function f(b: Base): string { return b.constructor.name; }",
        "function f(b: Base): boolean { return b.constructor === Sub; }",
        "function f(b: Base): boolean { return b instanceof Sub; }",
    ] {
        let program = format!("{body}\nfunction made(): Base {{ return new Sub(1); }}");
        assert_eq!(tagged_in(&program), ["Base", "Sub"], "{body}");
    }
}

/// No tag where the answer is the static type's: the class is not observed,
/// what is observed is another one, or no subclass instance is stored at it.
///
/// `constructor` of an array is not in the list: the array is erased before the
/// read, and an erased value may be an instance of any class.
#[test]
fn a_class_nothing_can_mistake_carries_no_tag() {
    let stored = "function made(): Base { return new Sub(1); }";
    for body in [
        format!("{stored}\nfunction f(b: Base): void {{ console.log(b.n); }}"),
        format!("{stored}\nfunction f(b: Base): string {{ return JSON.stringify(b); }}"),
        format!("{stored}\nfunction f(b: Other): void {{ console.log(b, b.constructor.name); }}"),
        format!("{stored}\nfunction f(b: Sub): void {{ console.log(b); }}"),
        "function f(b: Base): void { console.log(b, new Sub(1), b.constructor.name); }".to_owned(),
    ] {
        assert_eq!(tagged_in(&body), Vec::<String>::new(), "{body}");
    }
}

/// Printing a `Base` prints the fields of the subclass stored there, and an
/// instance in one of them is observed at that field's class: also when the
/// subclass gets there in two steps or the slot is an interface. A subclass
/// never stored at `Base` is not what prints.
#[test]
fn a_stored_instance_is_observed_with_its_fields() {
    let classes = r"
class Animal { constructor(readonly age: number) {} }
class Dog extends Animal {}
class Middle extends Base {}
class Keeper extends Middle { constructor(n: number, readonly inner: Animal) { super(n); } }
interface Counted { readonly n: number }
function show(b: Base): void { console.log(b); }
function showCounted(c: Counted): void { console.log(c); }
const keeper = new Keeper(1, new Dog(2));
";
    let hierarchies = ["Animal", "Base", "Dog", "Keeper", "Middle", "Sub"];
    for stored in [
        "show(keeper);",
        "const middle: Middle = keeper;\nshow(middle);",
    ] {
        assert_eq!(
            tagged_in(&format!("{classes}{stored}")),
            hierarchies,
            "{stored}"
        );
    }
    let interface = format!("{classes}showCounted(keeper);");
    assert_eq!(tagged_in(&interface), ["Animal", "Dog"], "{interface}");
    let apart = format!("{classes}show(new Sub(1));\nconsole.log(keeper.n);");
    assert_eq!(
        tagged_in(&apart),
        ["Base", "Keeper", "Middle", "Sub"],
        "{apart}"
    );
}
