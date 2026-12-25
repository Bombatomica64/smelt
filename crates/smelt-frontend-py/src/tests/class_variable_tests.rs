//! Class-body variables (`count = 0` in a class): constants, live class-level
//! storage, and the stores whose `CPython` meaning Smelt refuses.
use super::*;

/// Whether static field `name` of class `class` has live storage.
fn has_storage(ctx: &HirCtx, class_name: &str, name: &str) -> Result<bool, String> {
    let class = class_named(ctx, class_name)?;
    let field = class
        .static_fields
        .iter()
        .find(|field| symbol(ctx, field.name) == Ok(name))
        .ok_or_else(|| format!("missing class variable `{name}`"))?;
    Ok(field.storage.is_some())
}

/// The fields the constructor of `class_name` stores, in order, and its
/// parameters.
fn stored_by_constructor(
    source: &str,
    class_name: &str,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let constructor = class_named(&ctx, class_name)?
        .constructor
        .and_then(|item| usize::try_from(item.0).ok())
        .and_then(|index| ctx.krate.items.get(index));
    let Some(Item::Function(function)) = constructor else {
        return Err(format!("`{class_name}` has no constructor"));
    };
    let params = function
        .params
        .iter()
        .map(|param| symbol(&ctx, param.name).map(ToOwned::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let body = function
        .body
        .and_then(|body| usize::try_from(body.0).ok())
        .and_then(|index| ctx.krate.bodies.get(index))
        .ok_or("the constructor has no body")?;
    let mut stored = Vec::new();
    for stmt in &body.stmts {
        let Stmt::Assign { target, .. } = stmt else {
            continue;
        };
        let place = usize::try_from(target.0)
            .ok()
            .and_then(|index| body.exprs.get(index))
            .map(|expr| &expr.kind);
        if let Some(ExprKind::Field { field, .. }) = place {
            stored.push(symbol(&ctx, *field)?.to_owned());
        }
    }
    Ok((stored, params))
}

/// Fails unless the constructor of `class_name` stores the fields `stored` and
/// has the parameters `params`.
fn ensure_constructor(
    source: &str,
    class_name: &str,
    stored: &[&str],
    params: &[&str],
) -> TestResult {
    let (found_stored, found_params) = stored_by_constructor(source, class_name)?;
    ensure_eq(
        &found_stored.join(" "),
        &stored.join(" "),
        "the fields the constructor stores",
    )?;
    ensure_eq(
        &found_params.join(" "),
        &params.join(" "),
        "the constructor's parameters",
    )
}

#[test]
fn class_variable_stored_through_its_class_gets_storage_and_others_stay_constant() -> TestResult {
    let source = py!(r"
class Counter:
    count = 0
    label = 'counter'

    def __init__(self) -> None:
        Counter.count += 1

    def text(self) -> str:
        return self.label + str(self.count)
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        has_storage(&ctx, "Counter", "count")?,
        "`Counter.count += 1` makes `count` live storage",
    )?;
    ensure(
        !has_storage(&ctx, "Counter", "label")?,
        "a never-stored class variable stays a constant",
    )
}

#[test]
fn class_variable_stored_through_cls_gets_storage() -> TestResult {
    let source = py!(r"
class Counter:
    count = 0

    @classmethod
    def bump(cls) -> None:
        cls.count += 1
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        has_storage(&ctx, "Counter", "count")?,
        "`cls.count += 1` makes `count` live storage",
    )
}

/// The subclass gets a value of its own, which starts absent.
#[test]
fn a_store_through_a_subclass_gives_it_storage() -> TestResult {
    let source = py!(r"
class Base:
    count = 0

class Child(Base):
    pass

class Other(Base):
    pass

def main() -> None:
    Child.count = 3
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        has_storage(&ctx, "Child", "count")? && !has_storage(&ctx, "Base", "count")?,
        "the class of the store has storage, the one whose value never changes has none",
    )?;
    ensure(
        !has_storage(&ctx, "Other", "count").unwrap_or(false),
        "a class that is given no value has none",
    )
}

/// `cls` is the class the method is called on: a subclass the program calls it
/// on has its own copy, which stores its own value.
#[test]
fn a_store_through_cls_is_of_the_class_called_on() -> TestResult {
    let source = py!(r"
class Base:
    count = 0

    @classmethod
    def bump(cls) -> None:
        cls.count += 1

class Child(Base):
    pass

class Other(Base):
    pass

def main() -> None:
    Child.bump()
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        has_storage(&ctx, "Base", "count")? && has_storage(&ctx, "Child", "count")?,
        "a class the method stores through has no storage",
    )?;
    ensure(
        !has_storage(&ctx, "Other", "count").unwrap_or(false),
        "a class the method is never called on has storage",
    )
}

/// `self.count = 5` gives that instance its own value, so instances have a
/// field, built with the class's value.
#[test]
fn a_class_variable_stored_on_an_instance_is_a_field_too() -> TestResult {
    let source = py!(r"
class Counter:
    count = 7

    def reset(self) -> None:
        self.count = 5
");
    ensure_constructor(source, "Counter", &["count"], &[])
}

#[test]
fn init_assignment_shadows_a_class_variable_with_an_instance_field() -> TestResult {
    let source = py!(r"
class Named:
    name = 'default'

    def __init__(self, given: str) -> None:
        self.name = given.upper()
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "Named", "Named { name: PyStr }")
}

/// An annotated value in a class body is what a new instance's field holds,
/// ahead of what `__init__` stores; a field it always stores first has none.
#[test]
fn a_constructor_stores_the_class_values_it_does_not_replace() -> TestResult {
    let source = py!(r"
class Square:
    side: float = 3.0
    name: str = 'square'

    def __init__(self, name: str) -> None:
        self.name = name
");
    ensure_constructor(source, "Square", &["side", "name"], &["name"])
}

/// A base whose constructor reads the attribute takes a subclass's value; one
/// that does not look at it takes none.
#[test]
fn a_base_constructor_takes_the_subclass_value_it_reads() -> TestResult {
    let source = py!(r"
class Shape:
    side: int = 3
    steps: int = 2

    def __init__(self) -> None:
        self.area: int = self.side * self.side

class Big(Shape):
    side: int = 4
    steps: int = 5
");
    ensure_constructor(
        source,
        "Shape",
        &["side", "steps", "area"],
        &["__smelt$class$side"],
    )
}

/// With no subclass giving another value there is no such parameter.
#[test]
fn a_base_constructor_without_an_overridden_value_takes_none() -> TestResult {
    let source = py!(r"
class Shape:
    side: int = 3

    def __init__(self) -> None:
        self.area: int = self.side * self.side

class Same(Shape):
    pass
");
    ensure_constructor(source, "Shape", &["side", "area"], &[])
}

/// A value a subclass gives anew is its own: a store through the class above
/// does not reach it.
#[test]
fn a_store_through_the_class_does_not_reach_a_value_given_anew_below() -> TestResult {
    let source = py!(r"
class Config:
    debug: bool = False

class Sub(Config):
    debug: bool = True

Config.debug = True
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        has_storage(&ctx, "Config", "debug")? && !has_storage(&ctx, "Sub", "debug")?,
        "the class of the store has storage, the one whose value never changes has none",
    )
}

/// `Outer.Inner.depth` reads the nested class's attribute.
#[test]
fn an_attribute_of_a_nested_class_is_read_through_it() -> TestResult {
    let source = py!(r"
class Outer:
    class Inner:
        depth: int = 2

n: int = Outer.Inner.depth
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx).map(drop)
}

/// Two nested classes may share a name: the one whose constructor reads the
/// attribute still takes the subclass's value, whatever the other does.
#[test]
fn nested_classes_of_one_name_keep_their_own_constructors() -> TestResult {
    let source = py!(r"
class First:
    class Inner:
        side: int = 3

        def __init__(self) -> None:
            self.area: int = self.side * self.side

class Second:
    class Inner:
        side: int = 5

class Sub(First.Inner):
    side: int = 4
");
    ensure_constructor(
        source,
        "First.Inner",
        &["side", "area"],
        &["__smelt$class$side"],
    )
}
