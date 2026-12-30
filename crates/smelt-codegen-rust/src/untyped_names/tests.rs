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
        let mut program = String::new();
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
        let found = spelled(&mir, &names.records());
        if found != words(&case["marked"]) {
            wrong.push(format!("{}: {found:?}", case["name"]));
        }
        asked = asked.saturating_add(1);
    }
    assert_eq!(asked, 11);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
