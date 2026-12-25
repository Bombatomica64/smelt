//! Functions over a class's type parameter that the class stores
//! (`crate::stored_callables`, `crate::stored_shapes`).

use super::*;

/// The calling form of `Bus<number>`'s listeners is that of the class, and a
/// function type of the same parameters outside the class follows it. Without
/// such a class a callback takes its number by value.
#[test]
fn a_stored_callback_has_one_calling_form() {
    let list = "const all: ((value: number) => void)[] = [];\nall.push((value) => { console.log(value); });\n";
    let alone = source_for(&format!("{list}all[0](1);\n"));
    assert!(
        alone.contains("SmeltList<::std::rc::Rc<dyn Fn(f64)"),
        "{alone}"
    );
    let stored = source_for(&format!(
        "class Bus<T> {{ listeners: ((value: T) => void)[] = []; }}\n{list}const bus = new Bus<number>();\nbus.listeners = all;\nbus.listeners[0](1);\n"
    ));
    assert!(
        stored.contains("listeners: SmeltList<::std::rc::Rc<dyn Fn(&T)"),
        "{stored}"
    );
    assert!(
        stored.contains("SmeltList<::std::rc::Rc<dyn Fn(&f64)"),
        "{stored}"
    );
    assert!(
        !stored.contains("SmeltList<::std::rc::Rc<dyn Fn(f64)"),
        "{stored}"
    );
}

/// Functions of one calling form convert by one generic implementation, however
/// many classes and type arguments store them.
#[test]
fn a_calling_form_has_one_conversion() {
    let source = source_for(
        r#"
class Left<T> { all: ((value: T) => string)[] = []; constructor(public value: T) {} }
class Right<T> { named: ((value: T) => string)[] = []; constructor(public value: T) {} }
const left = new Left<number | string>(1);
const right = new Right<boolean | string>(true);
const leftAny: any = left;
const rightAny: any = right;
const leftSeen: Left<number> = leftAny;
const rightSeen: Right<boolean> = rightAny;
left.all.push((value) => `${value}`);
right.named.push((value) => `${value}`);
console.log(leftSeen.all[0](2), rightSeen.named[0](false));
"#,
    );
    let conversions = source
        .lines()
        .filter(|line| line.contains("SmeltFromUnknown for ::std::rc::Rc<dyn Fn(&SmeltA0)"))
        .count();
    assert_eq!(conversions, 1, "{source}");
}
