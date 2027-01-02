//! Which records' objects may have a name without a type.

use serde_json::Value;
use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::*;

/// The MIR of TypeScript `ts`.
fn mir_of(ts: &str) -> Option<Mir> {
    let mut ctx = HirCtx::new();
    let found = to_hir(ts, FileId(0), &mut ctx);
    assert!(found.is_ok(), "{ts}\n{found:?}");
    let mut mir = smelt_mir::lower_hir(&ctx.krate).ok()?;
    smelt_mir::opt::optimize(&mut mir);
    Some(mir)
}

/// The source names of the records of `mir` among `records`, in order.
fn spelled(mir: &Mir, records: &HashSet<Symbol>) -> Vec<String> {
    let mut found: Vec<_> = records
        .iter()
        .filter_map(|record| Some(mir.symbols.get(*record)?.to_owned()))
        .collect();
    found.sort();
    found
}

/// One way for the record `P` of a program to get a name without a type, or for all
/// its names to have one. `Q` and `R` are other records, `W` holds a `P` and `V` a `Q`.
const PROGRAMS: [(&str, &str, &str); 34] = [
    (
        "nothing",
        "const p: P = { x: 1, p: 1 }; console.log(p, p.x);",
        "",
    ),
    ("an argument", "put({ x: 1, p: 1 } as P);", "P"),
    (
        "a comparison",
        "const p: P = { x: 1, p: 1 }; const u: unknown = 1; console.log(p === u, typeof p);",
        "",
    ),
    (
        "the value it came from",
        "const raw: any = JSON.parse(text); const p: P = raw; raw.x = 's'; console.log(p);",
        "P",
    ),
    (
        "a parsed value",
        "const p = JSON.parse(text) as P; console.log(p.x);",
        "",
    ),
    (
        "a parsed value that is moved",
        "const raw: any = JSON.parse(text); const p: P = raw; console.log(p.x);",
        "",
    ),
    (
        "a parsed value that is kept",
        "const raw: any = JSON.parse(text); const p: P = raw; console.log(p.x, raw.x);",
        "P",
    ),
    (
        "a parsed value that is taken twice",
        "const raw: any = JSON.parse(text); const p: P = raw; const q: Q = raw; console.log(p.x, q.x);",
        "P Q",
    ),
    (
        "a thrown value",
        "function fail(p: P): void { throw p; } try { fail({ x: 1, p: 1 }); } catch (caught) { console.log(caught); }",
        "P",
    ),
    (
        "a class that another extends",
        "class Base { x = 1; } class Sink extends Base { y = 2; } put(new Base()); console.log(new Sink());",
        "Sink",
    ),
    (
        "a property of a record and of a dictionary",
        "function seen(all: Record<string, Q>): void { console.log(all.held); } const w: W = { held: { x: 1, p: 1 } }; seen(w); put(w.held);",
        "P Q W",
    ),
    (
        "a type parameter",
        "function lose<T>(value: T): void { put(value); } const p: P = { x: 1, p: 1 }; lose(p);",
        "P",
    ),
    (
        "a typed type parameter",
        "function same<T>(value: T): T { return value; } const p: P = { x: 1, p: 1 }; console.log(same(p).x);",
        "",
    ),
    (
        "two type parameters",
        "function lose<T>(value: T): void { put(value); } function on<U>(value: U): void { lose(value); } const p: P = { x: 1, p: 1 }; on(p);",
        "P",
    ),
    (
        "a second record",
        "function seen(q: Q): void { put(q); } const p: P = { x: 1, p: 1 }; seen(p);",
        "P Q",
    ),
    (
        "a third record",
        "function last(r: R): void { put(r); } function seen(q: Q): void { last(q); } const p: P = { x: 1, p: 1 }; seen(p);",
        "P Q R",
    ),
    (
        "a second record without one",
        "function seen(q: Q): void { console.log(q.x); } const p: P = { x: 1, p: 1 }; seen(p);",
        "",
    ),
    (
        "what holds it",
        "const w: W = { held: { x: 1, p: 1 } }; put(w);",
        "P W",
    ),
    (
        "what it is held by",
        "const w: W = { held: { x: 1, p: 1 } }; put(w.held);",
        "P",
    ),
    (
        "one property at two records",
        "function seen(v: V): void { put(v.held); } const w: W = { held: { x: 1, p: 1 } }; seen(w);",
        "P Q",
    ),
    (
        "a list",
        "const all: P[] = [{ x: 1, p: 1 }]; put(all);",
        "P",
    ),
    (
        "an element",
        "const all: P[] = [{ x: 1, p: 1 }]; put(all[0]);",
        "P",
    ),
    (
        "a map",
        "const all = new Map<string, P>(); all.set('a', { x: 1, p: 1 }); put(all.get('a'));",
        "P",
    ),
    (
        "a dictionary",
        "const all: Record<string, P> = { a: { x: 1, p: 1 } }; put(all);",
        "P",
    ),
    (
        "a tuple the other way round",
        "const pair: [P, Q] = [{ x: 1, p: 1 }, { x: 2 }]; const back: [Q, P] = pair; put(back[0]);",
        "P Q",
    ),
    (
        "a closure",
        "const p: P = { x: 1, p: 1 }; const later = (): void => put(p); later();",
        "P",
    ),
    (
        "an answer",
        "function give(): any { const p: P = { x: 1, p: 1 }; return p; } give();",
        "P",
    ),
    (
        "an async answer",
        "async function give(): Promise<any> { const p: P = { x: 1, p: 1 }; return p; } give();",
        "P",
    ),
    (
        "a yielded value",
        "function* give(): Generator<any> { const p: P = { x: 1, p: 1 }; yield p; } give();",
        "P",
    ),
    (
        "a function at another type",
        "const change: (p: P) => void = (value: unknown) => put(value); const p: P = { x: 1, p: 1 }; change(p);",
        "P",
    ),
    (
        "a method of a class",
        "interface Sink { take(p: P): void } class Any { take(value: any): void { put(value); } } const sink: Sink = new Any(); sink.take({ x: 1, p: 1 });",
        "P",
    ),
    (
        "a property written",
        "const u: { v: unknown } = { v: 1 }; const p: P = { x: 1, p: 1 }; u.v = p;",
        "P",
    ),
    (
        "a spread",
        "const p: P = { x: 1, p: 1 }; put({ ...p });",
        "",
    ),
    (
        "an assignment of properties",
        "const p: P = { x: 1, p: 1 }; Object.assign(p as any, { x: 's' });",
        "P",
    ),
];

/// Every way a value goes from one type to another, and those by which none does.
#[test]
fn a_record_is_named_without_a_type() {
    let mut wrong = Vec::new();
    for (what, body, expected) in PROGRAMS {
        let program = format!(
            "interface P {{ x: number; p: number }}\ninterface Q {{ x: number; q?: number }}\n\
             interface R {{ x: number; r?: number }}\ninterface W {{ held: P }}\ninterface V {{ held: Q }}\n\
             const text = '{{\"x\":1,\"p\":1}}';\nfunction put(value: any): void {{ value.x = 's'; }}\n{body}\n"
        );
        let Some(mir) = mir_of(&program) else {
            wrong.push(format!("{what}: no MIR"));
            continue;
        };
        let named: HashSet<_> = of(&mir)
            .records(false)
            .into_iter()
            .filter(|record| {
                mir.symbols
                    .get(*record)
                    .is_some_and(|name| ["P", "Q", "R", "W", "V", "Sink"].contains(&name))
            })
            .collect();
        let found = spelled(&mir, &named).join(" ");
        if found != expected {
            wrong.push(format!("{what}: `{found}`, not `{expected}`"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The strings of the JSON list `list`.
fn words(list: &Value) -> Vec<&str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// The `index`th container type of a shared case.
fn container_at(mir: &Mir, index: usize) -> Option<At> {
    let is_value = |ty: &Type| match index {
        0 => matches!(ty, Type::Float),
        1 => matches!(ty, Type::String),
        _ => matches!(ty, Type::Bool),
    };
    let mut types = mir.types.all().iter().zip(0_u32..);
    types.find_map(|(ty, position)| {
        let Type::JsMap(_, value) = ty else {
            return None;
        };
        mir.types.get(*value).is_some_and(is_value).then_some(At {
            owner: None,
            ty: TypeId(position),
        })
    })
}

/// The shared cases of `proofs/cases/names.json`, which `AnTT` runs on the model that
/// `proofs/src/Names.antt` proves right.
#[test]
fn the_groups_are_those_of_the_proof() {
    let cases: Value = serde_json::from_str(include_str!("../../../../proofs/cases/names.json"))
        .unwrap_or_default();
    let mut wrong = Vec::new();
    let mut asked = 0_usize;
    for case in cases["cases"].as_array().into_iter().flatten() {
        let records: Vec<_> = case["records"].as_object().into_iter().flatten().collect();
        // Each container type of a case is another of these.
        let containers = words(&case["containers"]);
        let mut program = String::new();
        for (container, spelled) in containers.iter().zip([
            "Map<string, number>",
            "Map<string, string>",
            "Map<string, boolean>",
        ]) {
            program.push_str(&format!(
                "type {container} = {spelled};\nexport function keep{container}(value: {container}): void {{}}\n"
            ));
        }
        for (record, held) in &records {
            let entries = held.as_object().into_iter().flatten();
            let properties: String = entries
                .filter_map(|(name, inner)| Some(format!("{name}: {}; ", inner.as_str()?)))
                .collect();
            program.push_str(&format!(
                "interface {record} {{ {properties}only{record}: number }}\n\
                 export function keep{record}(value: {record}): void {{}}\n"
            ));
        }
        let Some(mir) = mir_of(&program) else {
            wrong.push(format!("{}: no MIR", case["name"]));
            continue;
        };
        let at = |record: &str| {
            if let Some(index) = containers.iter().position(|name| *name == record) {
                return container_at(&mir, index);
            }
            let mut types = mir.types.all().iter().zip(0_u32..);
            types.find_map(|(ty, index)| {
                let Type::Class { name, .. } = ty else {
                    return None;
                };
                (mir.symbols.get(*name) == Some(record)).then_some(At {
                    owner: None,
                    ty: TypeId(index),
                })
            })
        };
        let mut names = Names::of(&mir);
        for pair in case["meets"].as_array().into_iter().flatten() {
            if let [one, other] = words(pair).as_slice()
                && let (Some(from), Some(slot)) = (at(one), at(other))
            {
                names.meet(from, slot);
            }
        }
        for lost in words(&case["untyped"]).into_iter().filter_map(at) {
            names.lose_type(lost);
        }
        names.settle();
        let found = spelled(&mir, &names.records(false));
        if found != words(&case["marked"]) {
            wrong.push(format!("{}: {found:?}", case["name"]));
        }
        let wider = !words(&case["wider"]).is_empty();
        if names.sees_containers_wider() != wider {
            wrong.push(format!("{}: containers, not {wider}", case["name"]));
        }
        asked = asked.saturating_add(1);
    }
    assert_eq!(asked, 16);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Ways a `Map` or a `Set` gets to another type than its own, and uses that leave it at
/// its own one.
const CONTAINERS: [(&str, &str, bool); 39] = [
    ("no container", "const p: P = { x: 1 }; put(p);", false),
    (
        "one that is used",
        "const m = new Map<string, number>([['a', 1]]); m.set('b', 2); m.set('a', (m.get('a') ?? 0) + 1);
         for (const [k, v] of m) { console.log(k, v); } console.log(m, m.size, [...m.keys()], m.has('a'));",
        false,
    ),
    (
        "a set that is used",
        "const s = new Set([1, 2]); s.add(3); console.log(s, [...s].map((n) => n + 1), s.has(1)); s.forEach((n) => console.log(n));",
        false,
    ),
    (
        "one of untyped values",
        "const m = new Map<string, unknown>(); m.set('a', 1); m.set('b', 'b'); console.log(m.get('a'));",
        false,
    ),
    (
        "one of containers",
        "const m = new Map<string, Set<number>>(); m.set('a', new Set([1])); m.get('a')?.add(2); console.log(m);",
        false,
    ),
    (
        "one in an object that is typed",
        "class Memo { entries = new Map<string, number>(); get(k: string): number { return this.entries.get(k) ?? 0; } }
         console.log(new Memo().get('a'));",
        false,
    ),
    (
        "one beside an object without a type",
        "const m = new Map<string, number>(); const p: P = { x: 1 }; put(p); console.log(m.size);",
        false,
    ),
    (
        "one whose text is taken",
        "const m = new Map<string, number>(); console.log(JSON.stringify(m), typeof m);",
        false,
    ),
    (
        "one in a union that is an enum",
        "function size(v: Map<string, number> | number): number { return typeof v === 'number' ? v : v.size; }
         console.log(size(1), size(new Map([['a', 1]])));",
        false,
    ),
    (
        "one that an async function answers",
        "async function load(): Promise<Map<string, number>> { return new Map([['a', 1]]); }
         async function run(): Promise<void> { const m = await load(); console.log(m.size); } run();",
        false,
    ),
    ("an argument", "const m = new Map<string, number>(); put(m);", true),
    (
        "one in an object whose values are listed",
        "class Memo { s = new Set<number>([1]); } const held = Object.values(new Memo()); console.log(held.length);",
        true,
    ),
    ("a set as an argument", "const s = new Set<number>(); put(s);", true),
    (
        "a wider entry type",
        "const m = new Map<string, number>(); const w: Map<string, unknown> = m; console.log(w.size);",
        true,
    ),
    (
        "a wider member type",
        "const s = new Set<number>(); const w: Set<number | string> = s; console.log(w.size);",
        true,
    ),
    (
        "one of untyped values without a type",
        "const m = new Map<string, unknown>(); put(m);",
        true,
    ),
    (
        "one inside another",
        "const m = new Map<string, Set<number>>(); const w: Map<string, Set<unknown>> = m; console.log(w.size);",
        true,
    ),
    (
        "one put into an untyped entry",
        "const all = new Map<string, unknown>(); all.set('a', new Map<string, number>()); console.log(all.size);",
        true,
    ),
    (
        "one in a list",
        "const all = [new Map<string, number>()]; const w: Map<string, unknown>[] = all; console.log(w.length);",
        true,
    ),
    (
        "one pushed to a list",
        "const all: unknown[] = []; all.push(new Set<number>()); console.log(all.length);",
        true,
    ),
    (
        "an object that holds one",
        "class Memo { entries = new Map<string, number>(); } put(new Memo());",
        true,
    ),
    (
        "an object that answers one",
        "const held = new Map<string, number>(); class Memo { x = 1; all(): Map<string, number> { return held; } } put(new Memo());",
        true,
    ),
    (
        "an object in an object that holds one",
        "class Memo { entries = new Map<string, number>(); } class Outer { memo = new Memo(); } put(new Outer());",
        true,
    ),
    (
        "a property at two records",
        "interface N { m: Map<string, number> } interface U { m: Map<string, unknown> }
         const n: N = { m: new Map() }; const u: U = n; console.log(u.m.size);",
        true,
    ),
    (
        "a thrown one",
        "try { throw new Map<string, number>(); } catch (caught) { console.log(caught); }",
        true,
    ),
    (
        "one that a callback takes",
        "function on(f: (m: Map<string, unknown>) => void): void { f(new Map()); } on((m: Map<string, any>) => console.log(m.size));
         const g: (m: Map<string, number>) => void = (m: Map<string, unknown>) => { console.log(m.size); }; g(new Map());",
        true,
    ),
    (
        "one of a type parameter's",
        "function size<T>(m: Map<string, T>): number { return m.size; } console.log(size(new Map([['a', 1]])));",
        true,
    ),
    (
        "one that a type parameter is",
        "function same<T>(value: T): T { return value; } console.log(same(new Map([['a', 1]])).size);",
        true,
    ),
    (
        "a receiver",
        "function size(this: { m: Map<string, number> }): number { return this.m.size; }
         console.log(size.call({ m: new Map() }));",
        true,
    ),
    (
        "a receiver of a function in an object",
        "const held = { m: new Map<string, number>(), size: function (): number { return this.m.size; } }; console.log(held.size());",
        true,
    ),
    (
        "a receiver of a method in an object",
        "const held = { m: new Map<string, number>(), size(): number { return this.m.size; } }; console.log(held.size());",
        true,
    ),
    (
        "a receiver behind an interface",
        "interface Held { m: Map<string, number>; size(): number } const held: Held = { m: new Map(), size() { return this.m.size; } };
         function ask(one: Held): number { return one.size(); } console.log(ask(held));",
        false,
    ),
    (
        "a receiver of a function given to an instance",
        "class Memo { m = new Map<string, number>(); size(): number { return 0; } } const held = new Memo();
         held.size = function (this: Memo): number { return this.m.size; }; console.log(held.size());",
        true,
    ),
    (
        "one that an operation nobody described gives",
        "const all = Array.from({ length: 2 }, () => new Map<string, number>()); console.log(all.length);",
        true,
    ),
    (
        "one beside a receiver",
        "const named = { name: 'n', text(): string { return this.name; } }; const s = new Set([1]); console.log(named.text(), s.size);",
        false,
    ),
    (
        "one in an object whose property is described",
        "class Memo { entries = new Map<string, number>(); } console.log(Object.getOwnPropertyDescriptor(new Memo(), 'entries')!.writable);",
        true,
    ),
    (
        "one in a union with a function of a value that may be absent",
        "function size(v: Map<string, number> | ((n: number | undefined) => void)): number { return typeof v === 'function' ? 0 : v.size; }
         console.log(size(new Map<string, number>()));",
        true,
    ),
    (
        "the values of an object",
        "class Memo { entries = new Map<string, number>(); } console.log(Object.values(new Memo()).length);",
        true,
    ),
    (
        "one in a union without a type",
        "function size(v: Map<string, number> | string | null | object): void { console.log(v); } size(new Map<string, number>());",
        true,
    ),
];

/// Every way a container gets another type, and the uses that give it none.
#[test]
fn a_container_is_seen_at_another_type() {
    let mut wrong = Vec::new();
    for (what, body, expected) in CONTAINERS {
        let program = format!(
            "interface P {{ x: number }}\nfunction put(value: any): void {{ value.x = 's'; }}\n{body}\n"
        );
        let Some(mir) = mir_of(&program) else {
            wrong.push(format!("{what}: no MIR"));
            continue;
        };
        if OtherNames::of(&mir).sees_containers_wider != expected {
            wrong.push(format!("{what}: not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Maps that are seen at another type, and how many types of `Map` may hold an entry of
/// another type for it: it takes a name that writes one.
const FOREIGN: [(&str, &str, usize); 9] = [
    (
        "only looked at without its type",
        "const m = new Map<string, number>([['a', 1]]); const raw: unknown = m; console.log(raw, m.get('a'));",
        0,
    ),
    (
        "beside a map that keeps its type",
        "const m = new Map<string, number>([['a', 1]]); const raw: unknown = m; console.log(raw, m.get('a'));
         const other = new Map<string, string>(); other.set('a', 'b'); console.log(other.get('a'));",
        0,
    ),
    (
        "beside one that another program part writes by a wider name",
        "const m = new Map<string, number>(); const wide: Map<string, unknown> = m; wide.set('a', 'x');
         const other = new Map<number, string>([[1, 'b']]); const listed: Iterable<[number, string]> = other;
         console.log(m.get('a'), other.get(1), [...listed]);",
        2,
    ),
    (
        "kept in a list, a dictionary and a record",
        "const maps: Map<string, number>[] = [new Map()]; maps[0].set('a', 1);
         const named: Record<string, Map<string, string>> = { a: new Map() }; named.a.set('a', 'b');
         const raw: unknown = named; console.log(raw, maps[0].get('a'), named.a.get('a'));",
        0,
    ),
    (
        "written by a wider name through a value without a type",
        "const m = new Map<string, number>(); const raw: unknown = m; const wide = raw as Map<string, string>;
         wide.set('a', 'x'); console.log(m.get('a'));",
        2,
    ),
    (
        "written by a wider name of what holds it",
        "const held: { m: Map<string, number> } = { m: new Map() }; const wide: { m: Map<string, unknown> } = held;
         wide.m.set('a', 'x'); console.log(held.m.get('a'));",
        2,
    ),
    (
        "written by a wider name",
        "const m = new Map<string, number>(); const wide: Map<string, unknown> = m; wide.set('a', 'x'); console.log(m.get('a'));",
        2,
    ),
    (
        "built at a wider type",
        "const wide: Map<string, unknown> = new Map([['a', 'x']]); const m = wide as Map<string, number>; console.log(m.get('a'));",
        2,
    ),
    (
        "written without its type",
        "const m = new Map<string, number>(); (m as any).set('a', 'x'); console.log(m.get('a'));",
        1,
    ),
];

#[test]
fn a_foreign_entry_takes_a_name_that_writes_it() {
    let mut wrong = Vec::new();
    for (name, program, expected) in FOREIGN {
        let Some(mir) = mir_of(program) else {
            wrong.push(format!("{name}: no MIR"));
            continue;
        };
        let foreign = OtherNames::of(&mir).foreign_maps;
        let maps =
            mir.types.all().iter().zip(0_u32..).filter(|(ty, index)| {
                matches!(ty, Type::JsMap(..)) && foreign.holds(TypeId(*index))
            });
        let found = maps.count();
        if found != expected {
            wrong.push(format!("{name}: {found}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
