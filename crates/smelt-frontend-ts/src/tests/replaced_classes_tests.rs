//! Decorators whose answer takes the place of a class.

/// What every program here starts with.
const KIT: &str = r"
type Made = new (...args: any[]) => object;
type Context = ClassDecoratorContext;
export const kept = <T extends Made>(value: T, _context: Context): T => value;
export const other = <T extends Made>(value: T, _context: Context): T => class extends value {};
export let loose = kept;
export const kit = { other, own<T extends Made>(value: T, _context: Context): T { return value; } };
";

/// Whether the decorator that `main`, which can import what [`KIT`] exports, gives
/// its one class is known, and then whether it answers that class.
fn answers_its_class(main: &str) -> Result<Option<bool>, String> {
    let main = format!("import {{ kept, kit, other }} from './kit.ts';\n{main}");
    let files = [("src/kit.ts", KIT), ("src/main.ts", main.as_str())];
    let facts = super::checker_facts(&files)?;
    let start = main.find('@').ok_or("no decorator")?;
    let start = u32::try_from(start).map_err(|error| error.to_string())?;
    let found = crate::ReplacedClasses::find(&files, Some(&facts));
    ensure!(
        found.has("src/main.ts", start) == found.of("src/main.ts").is_some(),
        "a decorator of no class: {main}"
    );
    Ok((found.of("src/main.ts")).map(|known| known.same.contains(&start)))
}

/// The build must evaluate a decorator that another function can have taken the
/// place of: the checker shows the first, whose type the second has too.
#[test]
fn a_decorator_is_known_where_its_name_always_means_it() -> Result<(), String> {
    for (main, known) in [
        ("@kept class A {}", true),
        ("@other class A {}", true),
        ("@kit.own class A {}", true),
        ("let held = kept; @held class A {}", false),
        ("let held = kept; held = other; @held class A {}", false),
        ("kit.own = other; @kit.own class A {}", false),
        ("kit['own'] = other; @kit.own class A {}", false),
        (
            "({ own: kit.own } = { own: other }); @kit.own class A {}",
            false,
        ),
        ("[kit.own] = [other]; @kit.own class A {}", false),
        (
            "let set = { own: kept }; set = { own: other }; @set.own class A {}",
            false,
        ),
        (
            "const set = Date.now() ? { own: kept } : { own: other }; @set.own class A {}",
            false,
        ),
        (
            "const set = { own: Date.now() ? kept : other }; @set.own class A {}",
            false,
        ),
        (
            "let held = kept; const set = { own: held }; @set.own class A {}",
            false,
        ),
        ("const set = { own: kept }; @set.own class A {}", true),
        (
            "class Set { static own = Date.now() ? kept : other; } @Set.own class A {}",
            false,
        ),
        ("class Set { static own = kept; } @Set.own class A {}", true),
        (
            "import * as all from './kit.ts'; @all.other class A {}",
            true,
        ),
        (
            "import * as all from './kit.ts'; class Field { other = 1; } @all.other class A {}",
            true,
        ),
        (
            "import * as all from './kit.ts'; @all.loose class A {}",
            false,
        ),
        (
            "import { loose as fixed } from './kit.ts'; @fixed class A {}",
            false,
        ),
        (
            "Object.assign(kit, { own: other }); @kit.own class A {}",
            false,
        ),
        ("@(Math.random() < 1 ? kept : other) class A {}", false),
    ] {
        ensure!(
            answers_its_class(main)?.is_some() == known,
            "not {known}: {main}"
        );
    }
    Ok(())
}

/// A decorator that answers its parameter answers the class it got, unless the
/// parameter can hold another by then.
#[test]
fn a_parameter_that_is_written_is_another_class() -> Result<(), String> {
    for (body, is_the_first) in [
        ("return value;", true),
        ("value = class extends value {} as T; return value;", false),
    ] {
        let main = format!(
            "function one<T extends new (...args: any[]) => object>(value: T, _: \
             ClassDecoratorContext) {{ {body} }} @one class A {{}}"
        );
        let answer = answers_its_class(&main)?;
        ensure!(answer == Some(is_the_first), "{answer:?}: {main}");
    }
    Ok(())
}
