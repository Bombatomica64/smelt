//! Classes of one name in several modules (`distinct_classes.rs`).

use std::collections::HashSet;

use crate::distinct_classes::{DistinctClasses, ProgramModule};

/// The texts of `modules`, given by name and source in the order they are
/// lowered, once each class has a name of its own.
fn texts(modules: &[(&str, &str)]) -> Vec<String> {
    let distinct = DistinctClasses::of_program(&program(modules), &HashSet::new());
    modules
        .iter()
        .map(|(name, source)| distinct.text_of(&path(name), source).to_owned())
        .collect()
}

/// The path of the module `name`.
fn path(name: &str) -> String {
    format!("src/{}.py", name.replace('.', "/"))
}

/// The program `modules`.
fn program<'source>(modules: &[(&str, &'source str)]) -> Vec<ProgramModule<'source>> {
    modules
        .iter()
        .map(|(name, source)| ProgramModule {
            path: path(name),
            name: Some((*name).to_owned()),
            source,
        })
        .collect()
}

/// A program whose class names are all different keeps its texts.
#[test]
fn different_names_stay() {
    let shop = "class Order: ...\n";
    let main = "from shop import Order as ShopOrder\nx = ShopOrder()\n";
    assert_eq!(texts(&[("shop", shop), ("main", main)]), [shop, main]);
}

/// The class before the last gets a number, and every way to write it has it.
#[test]
fn every_use_has_the_new_name() {
    let shop = "class Order:\n    def next(self) -> 'Order': ...\n";
    let stock = "import shop\nfrom shop import Order as Base\nclass Order(Base): ...\nx: 'list[Base]' = [shop.Order()]\n";
    assert_eq!(
        texts(&[("shop", shop), ("stock", stock)]),
        [
            "class Order_1:\n    def next(self) -> 'Order_1': ...\n",
            "import shop\nfrom shop import Order_1 as Order_1\nclass Order(Order_1): ...\nx: 'list[Order_1]' = [shop.Order_1()]\n",
        ]
    );
}

/// A name that is something else where it is read stays.
#[test]
fn a_name_of_another_value_stays() {
    let shop = "class Order: ...\n";
    let stock = "class Order: ...\n";
    let main = "from shop import Order\ndef f(Order: int) -> int:\n    return Order\nx = [Order for Order in [1]]\ny = Order()\nt = 'Order'\n";
    let [_, _, read] = texts(&[("shop", shop), ("stock", stock), ("main", main)])
        .try_into()
        .unwrap_or_default();
    assert_eq!(
        read,
        "from shop import Order_1\ndef f(Order: int) -> int:\n    return Order\nx = [Order for Order in [1]]\ny = Order_1()\nt = 'Order'\n"
    );
}

/// A name made for a class is not one the program has.
#[test]
fn a_made_name_is_new() {
    let shop = "class Order: ...\ndef Order_1() -> int: ...\n";
    let stock = "class Order: ...\n";
    assert_eq!(
        texts(&[("shop", shop), ("stock", stock)]),
        ["class Order_1_: ...\ndef Order_1() -> int: ...\n", stock]
    );
}

/// Star imports, packages that export a class again and relative imports lead
/// to the class.
#[test]
fn imports_are_followed() {
    let inner = "class Order: ...\n";
    let package = "from .inner import Order\n";
    let own = "class Order: ...\n";
    let main = "from pkg import *\nimport pkg\nx = (Order(), pkg.Order(), pkg.inner.Order())\n";
    let modules = [
        ("pkg.inner", inner),
        ("pkg", package),
        ("own", own),
        ("main", main),
    ];
    let mut program = program(&modules);
    program[1].path = "src/pkg/__init__.py".to_owned();
    let distinct = DistinctClasses::of_program(&program, &HashSet::new());
    let read = |place: usize| distinct.text_of(&program[place].path, program[place].source);
    assert_eq!(read(1), "from .inner import Order_1\n");
    assert_eq!(
        read(3),
        "from pkg import *\nimport pkg\nx = (Order_1(), pkg.Order_1(), pkg.inner.Order_1())\n"
    );
}

/// Places in the new text lead back to the source, and names to those written.
#[test]
fn what_is_reported_is_what_was_written() {
    use ruff_text_size::{TextRange, TextSize};
    let shop = "class Order: ...\nx = Order()\ny = 1\n";
    let distinct = DistinctClasses::of_program(
        &program(&[("shop", shop), ("stock", "class Order: ...\n")]),
        &HashSet::new(),
    );
    let place = |text: &str, part: &str| {
        let start = text.find(part).unwrap_or_default();
        TextRange::at(
            TextSize::try_from(start).unwrap_or_default(),
            TextSize::of(part),
        )
    };
    let text = distinct.text_of("src/shop.py", shop);
    for (new, written) in [
        ("Order_1()", "Order()"),
        ("y = 1", "y = 1"),
        ("class", "class"),
    ] {
        let found = distinct
            .changed_text("src/shop.py", shop)
            .map(|changed| changed.written_range(place(text, new)));
        assert_eq!(found, Some(place(shop, written)));
    }
    assert_eq!(distinct.shown_name("Order_1"), "Order");
    assert_eq!(distinct.qualified_name("Order_1.Line"), "Order.Line");
    assert_eq!(
        distinct.shown_message("no `Order_1`").as_deref(),
        Some("no `Order`")
    );
}

/// A TypeScript type keeps its name, and Python's class of that name gets
/// another, which no type has either.
#[test]
fn a_type_of_the_other_language_keeps_its_name() {
    let taken = ["Order", "Order_1"].map(str::to_owned).into();
    let source = "class Order: ...\nclass Line: ...\n";
    let distinct = DistinctClasses::of_program(&program(&[("shop", source)]), &taken);
    assert_eq!(
        distinct.text_of("src/shop.py", source),
        "class Order_1_: ...\nclass Line: ...\n"
    );
}

/// A builtin exception keeps its name, which the runtime raises it by.
#[test]
fn a_builtin_exception_keeps_its_name() {
    let shop = "class TimeoutError(Exception): ...\ndef f(e: TimeoutError): ...\n";
    let main = "import shop\nx = shop.TimeoutError\ny = TimeoutError\n";
    assert_eq!(
        texts(&[("shop", shop), ("main", main)]),
        [
            "class TimeoutError_1(Exception): ...\ndef f(e: TimeoutError_1): ...\n",
            "import shop\nx = shop.TimeoutError_1\ny = TimeoutError\n",
        ]
    );
}
