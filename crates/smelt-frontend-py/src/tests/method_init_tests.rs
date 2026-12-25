//! Which classes run `__init__` as a method of the instance being made, rather
//! than make an instance of the base and copy its fields.
use super::*;

/// The classes of `source` whose `__init__` is a method, in order.
fn method_init_classes(source: &str) -> Result<String, String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let mut names = Vec::new();
    for item in &ctx.krate.items {
        let Item::Class(class) = item else { continue };
        let has_init = class.methods.iter().any(|id| {
            matches!(ctx.krate.items.get(usize::try_from(id.0).unwrap_or(usize::MAX)), Some(Item::Function(function))
                if ctx.krate.symbols.source(function.name) == Some("__init__"))
        });
        if has_init {
            names.push(symbol(&ctx, class.name)?);
        }
    }
    Ok(names.join(" "))
}

/// Check the classes of a program where `Base.__init__` runs `init`, and `Sub`,
/// with the members `sub`, inherits it.
fn check(init: &str, sub: &str, expected: &str) -> TestResult {
    let source = format!(
        "class Other:\n    def __init__(self) -> None:\n        self.n = 1\n\n\nclass Base:\n    def __init__(self) -> None:\n        self.size = 0\n        {init}\n\n    def setup(self) -> None:\n        self.size = 1\n\n    def outer(self) -> None:\n        self.setup()\n\n\nclass Sub(Base):\n    {sub}\n\n\nseen: list[Base] = []\nSub()\n"
    );
    let found = method_init_classes(&source)?;
    if found == expected {
        return Ok(());
    }
    Err(format!(
        "with `{init}` and `{sub}`: `{found}`, not `{expected}`"
    ))
}

/// A subclass that overrides `setup`.
const OVERRIDES: &str = "def setup(self) -> None:\n        self.size = 2";

#[test]
fn an_init_that_calls_an_overridden_method_is_a_method() -> TestResult {
    check("self.setup()", OVERRIDES, "Base")?;
    check("self.outer()", OVERRIDES, "Base")?;
    check(
        "self.setup()",
        "def __init__(self) -> None:\n        super().__init__()\n\n    def setup(self) -> None:\n        self.size = 2",
        "Base Sub",
    )
}

#[test]
fn an_init_that_hands_the_instance_out_is_a_method() -> TestResult {
    check("seen.append(self)", "pass", "Base")?;
    check("print(type(self).__name__)", "pass", "Base")
}

#[test]
fn an_init_that_does_not_depend_on_the_instance_is_a_constructor() -> TestResult {
    check("self.size += 1", OVERRIDES, "")?;
    check("self.setup()", "pass", "")?;
    check(
        "self.setup()",
        "def other(self) -> int:\n        return 1",
        "",
    )?;
    // The subclass's own `__init__` does not run the base's.
    check(
        "self.setup()",
        "def __init__(self) -> None:\n        self.size = 3\n\n    def setup(self) -> None:\n        self.size = 2",
        "",
    )
}

#[test]
fn an_init_of_every_kind_of_class_can_be_a_method() -> TestResult {
    let setup = |class: &str, text: &str| {
        format!("{class}:\n    def setup(self) -> None:\n        print(\"{text}\")\n")
    };
    let init = "\n    def __init__(self) -> None:\n        self.setup()\n";
    let cases = [
        (
            format!("{}{init}", setup("class Base(Exception)", "base")),
            setup("class Sub(Base)", "sub"),
        ),
        (
            format!(
                "from typing import Generic, TypeVar\nT = TypeVar(\"T\")\n{}{init}",
                setup("class Base(Generic[T])", "base")
            ),
            setup("class Sub(Base[int])", "sub"),
        ),
        (
            format!(
                "from dataclasses import dataclass\n@dataclass\n{}\n    def __post_init__(self) -> None:\n        self.setup()\n",
                setup("class Base", "base")
            ),
            setup("class Sub(Base)", "sub"),
        ),
    ];
    for (base, sub) in cases {
        let source = format!("{base}\n\n{sub}\n\nSub()\n");
        let found = method_init_classes(&source)?;
        if found != "Base" {
            return Err(format!("`{found}` in\n{source}"));
        }
    }
    Ok(())
}
