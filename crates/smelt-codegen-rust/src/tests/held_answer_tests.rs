//! What a function of a record that a generic class holds may give where the class is
//! seen at other type arguments (`crate::class_widening`).

use super::*;

/// The type of the property `x` of `Page<V>`, and whether a `Store<V>` that holds a page
/// can be seen as a `Store<unknown>`. What an answer not known to be the same object
/// there gives would be a copy, and a write to it would be lost.
const PROPERTIES: [(&str, bool); 36] = [
    ("() => V", true),
    ("() => V | undefined", true),
    ("() => V | string", true),
    ("() => number", true),
    ("() => Map<string, number>", true),
    ("() => Box<V>", true),
    ("() => Box<V> | undefined", true),
    ("() => Box<Box<V>>", true),
    ("() => V[]", true),
    ("() => V[] | undefined", true),
    ("() => V[][]", true),
    ("() => Box<V>[]", true),
    ("() => (Box<V> | undefined)[]", true),
    ("() => Page<V>", true),
    ("() => Giver<V>", true),
    ("() => Holder<V>", true),
    ("(given: V[]) => V", true),
    ("() => Map<string, V>", false),
    ("() => Map<string, Box<V>>", false),
    ("() => Map<string, V> | undefined", false),
    ("(() => Map<string, V>) | undefined", false),
    ("() => Map<string, V>[]", false),
    ("() => Promise<V>", false),
    ("() => Promise<Map<string, V>>", false),
    ("() => Set<V>", false),
    ("() => Record<string, V>", false),
    ("() => [V, number]", false),
    ("() => [V, number][]", false),
    ("() => Box<V> | string", false),
    ("() => V[] | string", false),
    ("() => Bag<V>", false),
    ("() => MapGiver<V>", false),
    ("() => () => V", false),
    // Main converts a record with such a property as a whole, and so does this.
    ("Map<string, V>", true),
    ("[V, number]", true),
    ("Record<string, V>", true),
];

/// The crate of a program in which a `Store` holds a page whose `x` is a `ty`.
fn emitted(ty: &str) -> Result<String, String> {
    let program = format!(
        "interface Box<V> {{ value: V }}
         interface Bag<V> {{ own: V; map: Map<string, V> }}
         interface Giver<V> {{ give: () => Box<V> }}
         interface MapGiver<V> {{ give: () => Map<string, V> }}
         class Holder<V> {{ constructor(public value: V) {{}} }}
         interface Page<V> {{ own: V; x: {ty} }}
         class Store<V> {{ page?: Page<V>; }}
         function touch(store: Store<unknown>): void {{ store.page!.own = 1; }}
         export function run(page: Page<string>): unknown {{
             const store = new Store<string>();
             store.page = page;
             touch(store);
             return page.own;
         }}"
    );
    let mut ctx = HirCtx::new();
    to_hir(&program, FileId(0), &mut ctx).map_err(|errors| format!("{errors:?}"))?;
    let mut mir = smelt_mir::lower_hir(&ctx.krate).map_err(|error| format!("{error:?}"))?;
    smelt_mir::opt::optimize(&mut mir);
    emit_source(&mir).map_err(|error| error.to_string())
}

/// An answer is the object the function gives, or the program is refused by the names of
/// the class, the record and the property.
#[test]
fn a_held_function_gives_the_same_object_or_is_refused() {
    let mut wrong = Vec::new();
    for (ty, handed_on) in PROPERTIES {
        match emitted(ty) {
            // Without a view of the class nothing is asked of the answer.
            Ok(source) if handed_on && source.contains("struct StoreSmeltViewOf") => {}
            Ok(_) if handed_on => wrong.push(format!("{ty}: no view of the class")),
            Ok(_) => wrong.push(format!("{ty}: not refused")),
            Err(message) => {
                let names = ["`Store`", "a write to it would be lost"]
                    .iter()
                    .all(|part| message.contains(part));
                // The function of a record that the answer gives is the one named there.
                let property = if ty.contains("MapGiver") {
                    "the function `give` of the `MapGiver`"
                } else {
                    "the function `x` of the `Page`"
                };
                if handed_on || !names || !message.contains(property) {
                    wrong.push(format!("{ty}: {message}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The refusal says what to write, except for a tuple, which generic code copies too.
#[test]
fn the_refusal_says_what_to_write_where_that_helps() {
    let advice = "function use<T>(value: Store<T>)";
    let of = |ty: &str| emitted(ty).err().unwrap_or_default();
    assert!(of("() => Map<string, V>").contains(advice));
    let tuple = of("() => [V, number]");
    assert!(tuple.contains("`x`") && !tuple.contains(advice), "{tuple}");
}
