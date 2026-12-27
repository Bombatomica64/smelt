//! Which attributes an instance may be left without, by the class's
//! constructor: their fields are kept as optionals, the others plainly.
use super::*;

/// The attributes of `class_name` kept as optionals, in order. Every attribute
/// of the sources below is an `int`.
fn may_be_unset(source: &str, class_name: &str) -> Result<Vec<String>, String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let mut names = Vec::new();
    for field in &class_named(&ctx, class_name)?.fields {
        if matches!(ctx.krate.types.get(field.ty), Some(Type::Optional(..))) {
            names.push(symbol(&ctx, field.name)?.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Check `may_be_unset` of the class `A` with the attributes `x` and `y` and the
/// constructor `body`, for each `(body, expected)`.
fn check_constructors(cases: &[(&str, &str)]) -> TestResult {
    for (body, expected) in cases {
        let source = format!(
            "class A:\n    x: int\n    y: int\n\n    def __init__(self, go: bool, n: int) -> None:\n        {}\n\n    def fill(self) -> None:\n        self.x = 1\n\n    def show(self) -> int:\n        return self.x\n\n\ndef keep(a: A) -> None:\n    print(a.show())\n",
            body.replace('\n', "\n        ")
        );
        let found = may_be_unset(&source, "A")?.join(" ");
        if found != *expected {
            return Err(format!(
                "`{body}` may leave out `{found}`, not `{expected}`"
            ));
        }
    }
    Ok(())
}

#[test]
fn a_constructor_that_always_stores_keeps_plain_fields() -> TestResult {
    check_constructors(&[
        ("self.x = n\nself.y = n", ""),
        (
            "if go:\n    self.x = 1\nelse:\n    self.x = 2\nself.y = 1",
            "",
        ),
        (
            "if go:\n    raise ValueError(n)\nself.x = 1\nself.y = 1",
            "",
        ),
        ("self.x, self.y = n, n", ""),
        ("self.fill()\nself.y = self.x", ""),
        (
            "try:\n    self.x = int(\"1\")\nexcept ValueError:\n    self.x = 0\nfinally:\n    self.y = 1",
            "",
        ),
        (
            "while True:\n    self.x = 1\n    self.y = 1\n    if go:\n        break",
            "",
        ),
        ("self.x = 1\nself.y = self.show()", ""),
    ])
}

#[test]
fn a_path_without_a_store_leaves_the_attribute_out() -> TestResult {
    check_constructors(&[
        ("pass", "x y"),
        ("if go:\n    self.x = 1\nself.y = 1", "x"),
        ("self.y = 1\nif go:\n    return\nself.x = 1", "x"),
        ("for i in range(n):\n    self.x = i\nself.y = 1", "x"),
        (
            "try:\n    self.x = int(\"1\")\nexcept ValueError:\n    pass\nself.y = 1",
            "x",
        ),
        ("if go:\n    self.fill()\nself.y = 1", "x"),
    ])
}

#[test]
fn a_look_at_the_attribute_before_its_store_counts() -> TestResult {
    check_constructors(&[
        ("self.y = self.x\nself.x = 1", "x"),
        ("self.y = self.show()\nself.x = 1", "x"),
        ("self.y = 0\nself.x += 1", "x"),
        // The callee may look at either.
        ("keep(self)\nself.x = 1\nself.y = 1", "x y"),
        ("self.x = 1\nself.y = 1\nkeep(self)", ""),
    ])
}

#[test]
fn a_hierarchy_keeps_an_attribute_one_way() -> TestResult {
    let related = "class Base:\n    x: int\n\nclass Set(Base):\n    def __init__(self) -> None:\n        self.x = 1\n\nclass Other:\n    x: int\n\n    def __init__(self) -> None:\n        self.x = 1\n";
    for (class_name, expected) in [("Base", "x"), ("Set", "x"), ("Other", "")] {
        let found = may_be_unset(related, class_name)?.join(" ");
        if found != expected {
            return Err(format!(
                "`{class_name}` keeps `{found}` as optionals, not `{expected}`"
            ));
        }
    }
    Ok(())
}

#[test]
fn an_abstract_class_has_no_instances_to_leave_out() -> TestResult {
    let source = "from abc import ABC, abstractmethod\n\nclass Base(ABC):\n    x: int\n\n    @abstractmethod\n    def show(self) -> int: ...\n\nclass Set(Base):\n    def __init__(self) -> None:\n        self.x = 1\n\n    def show(self) -> int:\n        return self.x\n\nclass Given(Base):\n    x = 2\n\n    def show(self) -> int:\n        return self.x\n";
    for class_name in ["Base", "Set", "Given"] {
        let found = may_be_unset(source, class_name)?;
        if !found.is_empty() {
            return Err(format!("`{class_name}` keeps {found:?} as optionals"));
        }
    }
    Ok(())
}

#[test]
fn a_value_that_may_be_none_is_kept_in_a_tuple() -> TestResult {
    let mut ctx = HirCtx::new();
    lower_module(
        "from typing import Generic, TypeVar\n\nT = TypeVar(\"T\")\n\nclass A(Generic[T]):\n    plain: int\n    maybe: int | None\n    one: tuple[int]\n    pair: tuple[int, int]\n    given: T\n",
        &mut ctx,
    )?;
    let class = class_named(&ctx, "A")?;
    let mut wrapped = Vec::new();
    for field in &class.fields {
        let Some(&Type::Optional(present, _)) = ctx.krate.types.get(field.ty) else {
            return Err("an attribute without a store is kept plainly".to_owned());
        };
        if let Some(Type::Tuple(items)) = ctx.krate.types.get(present)
            && let [item] = items.as_slice()
            && !matches!(ctx.krate.types.get(*item), Some(Type::PyInt))
        {
            wrapped.push(symbol(&ctx, field.name)?.to_owned());
        }
    }
    if wrapped != ["maybe", "one", "given"] {
        return Err(format!("{wrapped:?} are kept in tuples"));
    }
    Ok(())
}

/// An abstract method that a subclass overrides runs at construction like any
/// other, here before the attribute is there.
#[test]
fn an_overridden_abstract_method_can_look_too_early() -> TestResult {
    let source = "from abc import ABC, abstractmethod\n\n\nclass Step(ABC):\n    def __init__(self) -> None:\n        self.setup()\n\n    @abstractmethod\n    def setup(self) -> None: ...\n\n\nclass Late(Step):\n    def __init__(self, extra: int) -> None:\n        super().__init__()\n        self.extra = extra\n\n    def setup(self) -> None:\n        print(self.extra)\n";
    let found = may_be_unset(source, "Late")?;
    if found == ["extra"] {
        return Ok(());
    }
    Err(format!("`Late` may be without {found:?}"))
}

/// A property is found on the class: reading one looks for no field, whatever
/// the type it returns.
#[test]
fn a_property_is_never_an_attribute_left_out() -> TestResult {
    let read = |members: &str| -> Result<bool, String> {
        let mut ctx = HirCtx::new();
        let source = format!(
            "class A:\n{members}\n\nclass B(A):\n    pass\n\ndef read(b: B) -> int | None:\n    return b.size\n"
        );
        lower_module(&source, &mut ctx)?;
        Ok(format!("{:?}", ctx.krate).contains("object has no attribute 'size'"))
    };
    if !read("    size: int | None")? {
        return Err("a declared attribute nothing stores is read unchecked".to_owned());
    }
    if read("    @property\n    def size(self) -> int | None:\n        return None")? {
        return Err("a property is read as an attribute that may be missing".to_owned());
    }
    Ok(())
}

#[test]
fn a_dataclass_field_left_out_of_the_constructor_may_be_unset() -> TestResult {
    let source = |finish: &str| {
        format!(
            "from dataclasses import dataclass, field\n\n\n@dataclass\nclass A:\n    x: int\n    y: int = field(init=False)\n    z: int = field(default=2, init=False)\n{finish}"
        )
    };
    let stores = "\n    def __post_init__(self) -> None:\n        self.y = self.x\n";
    for (finish, expected) in [("", "y"), (stores, "")] {
        let found = may_be_unset(&source(finish), "A")?.join(" ");
        if found != expected {
            return Err(format!("with `{finish}`: `{found}`, not `{expected}`"));
        }
    }
    Ok(())
}
