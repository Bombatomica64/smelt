//! Every read of the runtime that throws for an entry of another type runs under the
//! handler of the `try` it is written in.
//!
//! Two places decide that a `get` can throw: the runtime, where it answers from a map
//! of another type, and `smelt_mir`'s `lower::passes::map_entries`, which gives the
//! operation the handler's unwind edge. Which methods throw is read here from the
//! runtime the program carries, so one that starts to throw, or an operation that is
//! emitted as one of them, fails until the pass knows it.
//!
//! What such a program prints is pinned by the fixture
//! `foreign_reads_directly_in_a_try`.

use std::collections::BTreeSet;

use super::*;

/// What gives each container of [`OPERATIONS`] an entry of another type.
const SETUP: &str = r#"
interface Dog { name: string }
class Box { m = new Map<string, number>([["a", 1]]); o?: Map<string, number> }
function pick<M extends Map<string, number>>(m: M, k: string): number | undefined { try { return m.get(k); } catch { return -1; } }
function odd(m: Map<string, number>, d: Map<string, Dog>, l: Map<string, number[]>, s: Set<number>, w: WeakMap<Dog, number>, b: Box, a: Dog): void {
  (m as any).set("k", "odd"); (d as any).set("k", 7); (l as any).set("k", 7); (s as any).add("odd");
  (w as any).set(a, "odd"); (b.m as any).set("k", "odd");
}
"#;

/// One statement for each thing a program does to a `Map` or a `Set`.
const OPERATIONS: &[&str] = &[
    r#"console.log(m.get("k")! + 1);"#,
    r#"console.log((m.get("k") ?? 0) + 1);"#,
    r#"console.log(m.get("k")?.toFixed(1));"#,
    r#"m.get("k");"#,
    r#"const v = m.get("k"); console.log(typeof v);"#,
    r#"m.set("k", (m.get("k") ?? 0) + 1);"#,
    r#"m.set("k", m.get("k")! + 1);"#,
    r#"if (m.get("k")! > 1) console.log("big");"#,
    r#"let n = 0; while (n < 2 && m.get("k")! > 0) n++;"#,
    r#"switch (m.get("k")) { case 1: console.log("one"); }"#,
    r#"console.log(`v ${m.get("k")}`);"#,
    r#"console.log([m.get("a")!, m.get("k")!].length);"#,
    r#"console.log(m.get("k") === undefined, m.get("k") === 1);"#,
    r#"console.log(m.has("k") ? m.get("k")! * 2 : 0);"#,
    r#"if (!m.has("k")) m.set("k", 1); console.log(m.get("k"));"#,
    r#"console.log(b.m.get("k")! + 1, b.o?.get("k"));"#,
    r#"console.log(b.o?.get("k")! + 1);"#,
    r#"console.log(b.o!.get("k")! + 1);"#,
    r#"const { m: n } = b; console.log(n.get("k")! + 1);"#,
    r#"const u: Map<string, number> | Map<string, Dog> = a.name ? m : d; console.log(typeof u.get("k"));"#,
    r#"console.log([m][0]!.get("k")! + 1, [m][0]?.get("k"));"#,
    r#"const r: Record<string, Map<string, number>> = { m }; console.log(r["m"]!.get("k")! + 1, r["m"]?.get("k"));"#,
    r#"console.log(pick(m, "k"));"#,
    r#"console.log(new Map(m).get("k")! + 1);"#,
    r"console.log(w.get(a)! + 1);",
    r#"console.log(d.get("k")!.name);"#,
    r#"console.log(d.get("k")?.name ?? "none");"#,
    r#"const { name } = d.get("k")!; console.log(name);"#,
    r#"d.get("k")!.name = "x";"#,
    r#"console.log(l.get("k")!.length);"#,
    r#"l.get("k")!.push(2);"#,
    r#"console.log(l.get("k")![0]! + 1);"#,
    r#"for (const x of l.get("k")!) console.log(x);"#,
    r#"(l.get("k") ?? []).forEach((x) => console.log(x));"#,
    r"for (const v of m.values()) console.log(v + 1);",
    r"for (const [k, v] of m) console.log(k, v + 1);",
    r"for (const [k, v] of m.entries()) console.log(k, v + 1);",
    r"for (const k of m.keys()) console.log(k);",
    r"m.forEach((v, k) => console.log(k, v + 1));",
    r"const [[k, v]] = [...m]; console.log(k, v + 1);",
    r"console.log(Array.from(m.values(), (v) => v * 2).length);",
    r"console.log(Math.max(...m.values()));",
    r"console.log(Object.keys(Object.fromEntries(m)).length);",
    r"const it = m.values(); it.next(); console.log(it.next().value);",
    r#"m.set("k", 1).set("j", 2);"#,
    r#"console.log(m.delete("k"), m.size);"#,
    r"m.clear();",
    r"w.delete(a); w.set(a, 1); console.log(w.has(a));",
    r"for (const v of s) console.log(v + 1);",
    r"console.log([...s].length, new Set(s).size, s.has(1));",
    r"s.forEach((v) => console.log(v + 1));",
    r"const [x] = [...s]; console.log(x! + 1);",
    r"s.add(2); s.delete(2); s.clear();",
];

/// Each way a program gives the typed map `m` an entry of another type.
const STORES: &[&str] = &[
    r#"(m as any).set("k", "odd");"#,
    r#"(m as any)?.set("k", "odd");"#,
    r#"(m as any)["set"]("k", "odd");"#,
    r#"const name: string = "s" + "et"; (m as any)[name]("k", "odd");"#,
    r#"const { set } = m as any; set.call(m, "k", "odd");"#,
    r#"Map.prototype.set.call(m, "k", "odd" as any);"#,
    r#"const w: Map<string, unknown> = m; w.set("k", "odd");"#,
    r#"(m as unknown as Map<string, string>).set("k", "odd");"#,
    r#"const w: { set(key: string, value: unknown): unknown } = m; w.set("k", "odd");"#,
    r#"const put = <V>(to: Map<string, V>, v: V): void => { to.set("k", v); }; put<unknown>(m, "odd");"#,
];

/// The containers that may hold such an entry.
const CONTAINERS: &[&str] = &["SmeltJsMap<", "SmeltJsSet<"];

/// What else has methods of the same names.
const OTHERS: &[&str] = &["Vec<", "SmeltList<", "SmeltRecord<"];

/// The names of the functions of the `impl`s of `source` whose header has `of`, each
/// with its text.
fn methods<'a>(source: &'a str, of: &str) -> Vec<(&'a str, &'a str)> {
    let mut found = Vec::new();
    for block in source.split("\nimpl").skip(1) {
        let (header, rest) = block.split_once('\n').unwrap_or((block, ""));
        if !header.contains(of) {
            continue;
        }
        let body = rest.split_once("\n}").map_or(rest, |(body, _)| body);
        for function in body
            .split("\n    fn ")
            .flat_map(|text| text.strip_prefix("    fn ").into_iter().chain([text]))
        {
            let name = function.split(['(', '<']).next().unwrap_or_default();
            found.push((name, function));
        }
    }
    found
}

/// The methods of a `Map` and a `Set` of `source` that throw for an entry of another
/// type, each with its container: what asks the crossing that refuses it, directly or
/// through the store.
fn throwing_reads(source: &str) -> BTreeSet<(&str, &str)> {
    let mut asked = BTreeSet::from(["read"]);
    let inner: Vec<_> = [
        "SmeltSeenDict<",
        "SmeltSeenSet<",
        "SmeltJsMapStore<",
        "SmeltJsSetStore<",
    ]
    .iter()
    .flat_map(|of| methods(source, of))
    .collect();
    let asks = |text: &str, names: &BTreeSet<&str>| {
        names.iter().any(|name| text.contains(&format!(".{name}(")))
    };
    loop {
        let more: Vec<_> = inner
            .iter()
            .filter(|(name, text)| !asked.contains(name) && asks(text, &asked))
            .map(|(name, _)| *name)
            .collect();
        if more.is_empty() {
            break;
        }
        asked.extend(more);
    }
    CONTAINERS
        .iter()
        .flat_map(|of| {
            methods(source, of)
                .into_iter()
                .map(move |found| (*of, found))
        })
        .filter(|(_, (_, text))| asks(text, &asked))
        .map(|(of, (name, _))| (of, name))
        .collect()
}

/// `body` without what runs where a throw is caught.
fn outside_attempts(body: &str) -> String {
    let mut left = String::new();
    let mut rest = body;
    while let Some((before, attempt)) = rest.split_once("smelt_catch_panic(") {
        left.push_str(before);
        let mut depth = 1_usize;
        let end = attempt.find(|letter| {
            match letter {
                '(' => depth = depth.saturating_add(1),
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0
        });
        rest = end.map_or("", |at| &attempt[at..]);
    }
    left.push_str(rest);
    left
}

/// Whether `text`, of the function `body`, calls the method `name` of something that is
/// not declared there as another type than the container `of`.
fn calls(body: &str, text: &str, (of, name): (&str, &str)) -> bool {
    let call = format!(".{name}(");
    text.match_indices(&call).any(|(at, _)| {
        let before = &text[..at];
        let is_path = |letter: char| letter.is_alphanumeric() || "_.()".contains(letter);
        let path = &before[before.trim_end_matches(is_path).len()..];
        let root = path
            .split(['.', '(', ')'])
            .find(|part| !part.is_empty())
            .unwrap_or_default();
        let declared = body.split_once(&format!("{root}: ")).map_or("", |(_, ty)| {
            ty.trim_start_matches("&mut ").trim_start_matches('&')
        });
        !CONTAINERS
            .iter()
            .chain(OTHERS)
            .any(|other| *other != of && declared.starts_with(other))
    })
}

/// The reads of `f` that throw in the runtime of `source`, and those of them that no
/// attempt surrounds.
fn reads_of(source: &str) -> (Vec<&str>, Vec<&str>) {
    let body = emitted_function_body(source, "\nfn f(");
    let bare = outside_attempts(body);
    let throwing = throwing_reads(source);
    let called = |text: &str| {
        throwing
            .iter()
            .copied()
            .filter(|read| calls(body, text, *read))
            .map(|(_, name)| name)
            .collect()
    };
    (called(body), called(&bare))
}

/// Each operation on a map that holds such an entry, with one way to give it that.
#[test]
fn a_read_that_throws_in_the_runtime_has_the_handlers_edge() {
    let mut met = BTreeSet::new();
    let mut missed = Vec::new();
    for operation in OPERATIONS {
        let source = source_for(&format!(
            "{SETUP}function f(m: Map<string, number>, d: Map<string, Dog>, l: Map<string, number[]>, s: Set<number>, w: WeakMap<Dog, number>, b: Box, a: Dog): void {{\n  try {{ {operation} }} catch (e) {{ console.log(\"caught\"); }}\n}}\n"
        ));
        let (called, bare) = reads_of(&source);
        if !bare.is_empty() {
            missed.push(format!(
                "{operation} calls {bare:?} outside an attempt:\n{}",
                emitted_function_body(&source, "\nfn f(")
            ));
        }
        met.extend(called.into_iter().map(str::to_owned));
    }
    assert!(missed.is_empty(), "{}", missed.join("\n"));
    assert!(met.contains("get"), "{met:?}");
}

/// Each way to give a map such an entry, with one read of it.
#[test]
fn a_read_has_the_edge_however_the_entry_got_there() {
    for store in STORES {
        let source = source_for(&format!(
            "function g(m: Map<string, number>): void {{ {store} }}\nfunction f(m: Map<string, number>): void {{\n  try {{ console.log(m.get(\"k\")! + 1); }} catch (e) {{ console.log(\"caught\"); }}\n}}\n"
        ));
        let (called, bare) = reads_of(&source);
        assert_eq!(called, ["get"], "{store}");
        assert!(bare.is_empty(), "{store}");
    }
}

/// A program whose maps hold what their types say reads them as it does elsewhere.
#[test]
fn a_map_of_one_type_is_read_without_an_attempt() {
    let source = source_for(
        "function f(m: Map<string, number>): void { m.set(\"k\", 1); try { console.log(m.get(\"k\")! + 1); JSON.parse(\"1\"); } catch (e) { console.log(\"caught\"); } }\n",
    );
    let body = emitted_function_body(&source, "\nfn f(");
    assert!(outside_attempts(body).contains(".get("), "{body}");
}
