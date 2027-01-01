//! Which lists a program takes out of erased values (`crate::list_links`).

use std::collections::HashSet;

use super::*;
use crate::list_links::elements_crossing_from;

/// The types of a case and its casts as TypeScript source.
fn case_program(case: &serde_json::Value) -> String {
    let mut program = String::new();
    let names = |parts: &serde_json::Value| -> Vec<String> {
        let items = parts.as_array().into_iter().flatten();
        items
            .filter_map(|part| part.as_str().map(str::to_owned))
            .collect()
    };
    for (name, shape) in case["types"].as_object().into_iter().flatten() {
        if name == "unknown" {
            continue;
        }
        program.push_str(&if let Some(item) = shape["list"].as_str() {
            format!("type {name} = {item}[];\n")
        } else if shape["union"].is_array() {
            format!("type {name} = {};\n", names(&shape["union"]).join(" | "))
        } else {
            let fields = names(&shape["record"])
                .iter()
                .enumerate()
                .map(|(at, part)| {
                    // A record that holds itself ends somewhere.
                    let end = if part == name { " | undefined" } else { "" };
                    format!(" p{at}: {part}{end};")
                })
                .collect::<Vec<_>>()
                .concat();
            format!("interface {name} {{{fields} }}\n")
        });
    }
    for (at, cast) in case["casts"].as_array().into_iter().flatten().enumerate() {
        let (source, target) = (
            cast[0].as_str().unwrap_or_default(),
            cast[1].as_str().unwrap_or_default(),
        );
        program.push_str(&format!(
            "export function cast{at}(value: {source}, read: {target}): void {{ console.log(value, read); }}\n"
        ));
    }
    program
}

/// How a case hands its values on.
#[derive(Clone, Copy, Debug)]
enum Handed {
    /// `read = value as Read`.
    Cast,
    /// `read = value`.
    Moved,
}

/// Make the second parameter of each `cast` function of `mir` the first one.
fn hand_the_first_parameters_on(mir: &mut Mir, handed: Handed) {
    for function in &mut mir.functions {
        let &[taken, read] = function.params.as_slice() else {
            continue;
        };
        let slot = usize::try_from(read.0)
            .ok()
            .and_then(|at| function.locals.get(at));
        let (Some(target), Some(block)) = (slot.map(|local| local.ty), function.blocks.first_mut())
        else {
            continue;
        };
        let value = smelt_mir::Operand::Copy(smelt_mir::Place::Local(taken));
        let given = smelt_mir::Statement::Assign {
            dest: read,
            value: match handed {
                Handed::Cast => smelt_mir::Rvalue::UnknownCast { value, target },
                Handed::Moved => smelt_mir::Rvalue::Use(value),
            },
        };
        block.statements.insert(0, given);
    }
}

/// What codegen answers for a case.
fn answer(case: &serde_json::Value, handed: Handed) -> Option<&'static str> {
    let program = case_program(case);
    let mut ctx = HirCtx::new();
    let lowered = to_hir(&program, FileId(0), &mut ctx);
    assert!(lowered.is_ok(), "{lowered:?}\n{program}");
    let mut mir = smelt_mir::lower_hir(&ctx.krate).ok()?;
    hand_the_first_parameters_on(&mut mir, handed);
    let is_erased = |ty| matches!(mir.types.get(ty), Some(smelt_hir::Type::Unknown));
    let elements = elements_crossing_from(&mir, &is_erased);
    let mut kinds = elements
        .iter()
        .filter_map(|element| mir.types.get(*element));
    Some(if kinds.any(|kind| *kind == smelt_hir::Type::Float) {
        "linked"
    } else {
        "copied"
    })
}

/// The cases that the model of this rule answers too (`proofs/src/Crossed.antt`), each
/// as a program.
#[test]
fn a_value_handed_on_gives_lists_as_the_proof_says() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/crossed.json"))
            .unwrap_or_default();
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        for handed in [Handed::Cast, Handed::Moved] {
            let found = answer(case, handed);
            if case["answer"].as_str() != found {
                wrong.push(format!(
                    "{}, {handed:?}: {found:?}\n{}",
                    case["name"],
                    case_program(case)
                ));
            }
            answers.extend(found);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(answers, HashSet::from(["linked", "copied"]));
}

/// Whether the runtime of the program `source` links its lists.
fn is_linked(source: &str) -> bool {
    source_for(source).contains("fn smelt_list_sync")
}

/// Requirement: a typed list that is written as a list of erased items is one array, so
/// a program that reads an erased value as such a list, and has a typed list, links
/// them. Each program here has one such read and nothing else that asks for the link.
#[test]
fn a_typed_list_read_as_erased_items_is_linked() {
    let cut = "function cut(value: unknown): void { if (Array.isArray(value)) value.splice(0, 1); }\nconst nums: number[] = [3, 1];\n";
    let programs = [
        ("a test", "cut(nums);"),
        (
            "a field",
            "const held = { nums }; cut((held as { nums: unknown }).nums);",
        ),
        (
            "a type parameter",
            "function pass<T>(value: T): void { cut(value); }\npass(nums);",
        ),
        (
            "a function value",
            "const typed: (value: number[]) => void = cut; typed(nums);",
        ),
        (
            "a type parameter of a list",
            "function pass<T>(values: T[]): void { for (const value of values) cut(value); }\npass([nums]);",
        ),
    ];
    for (name, use_of_it) in programs {
        assert!(
            is_linked(&format!("{cut}{use_of_it}\nconsole.log(nums);\n")),
            "{name}"
        );
    }
    let in_a_try = "function cut(value: unknown): void { try { (value as unknown[]).splice(0, 1); } finally { console.log(1); } }\nconst nums: number[] = [3, 1];\ncut(nums);\nconsole.log(nums);\n";
    assert!(is_linked(in_a_try), "in a `try`");
    let read_in_a_try = "export function grow(value: any): void { try { const nums: number[] = value.nums; nums.push(1); } finally { console.log(1); } }\n";
    assert!(is_linked(read_in_a_try), "read in a `try`");
}

/// Requirement: an array in an erased part of a value is the list that typed code reads
/// there after the value goes to a slot of a type with a list in that part. Each program
/// does it once, in one way, and pushes to the list.
#[test]
fn a_list_in_a_part_read_typed_is_linked() {
    let types = "interface Loose { xs: any }\ninterface Tight { xs: number[] }\nconst raw: any = JSON.parse(\"[1]\");\nconst loose: Loose = { xs: raw };\n";
    let add = "function add(xs: number[]): void { xs.push(9); }\n";
    let programs = [
        ("a record", "const tight: Tight = loose; tight.xs.push(9);"),
        (
            "a cast record",
            "const tight = loose as Tight; tight.xs.push(9);",
        ),
        (
            "an argument",
            "function grow(tight: Tight): void { tight.xs.push(9); }\ngrow(loose);",
        ),
        (
            "a map",
            "const held = new Map<string, unknown>([[\"a\", raw]]); (held as Map<string, number[]>).get(\"a\")!.push(9);",
        ),
        (
            "a tuple",
            "const pair: [string, unknown] = [\"a\", raw]; (pair as [string, number[]])[1].push(9);",
        ),
        (
            "a parameter",
            "const given: (xs: any) => void = add; given(raw);",
        ),
        (
            "a cast parameter",
            "const given = add as (xs: any) => void; given(raw);",
        ),
        (
            "a result",
            "function get(): unknown { return raw; }\nconst typed = get as () => number[]; typed().push(9);",
        ),
    ];
    for (name, use_of_it) in programs {
        assert!(
            is_linked(&format!("{types}{add}{use_of_it}\nconsole.log(raw);\n")),
            "{name}"
        );
    }
}

/// Cost requirement: a program with only typed lists, or with only erased ones, links
/// none.
#[test]
fn lists_of_one_kind_are_not_linked() {
    let typed = "export function count(value: unknown, nums: number[]): number { nums.push(1); return value === null ? 0 : nums.length; }\n";
    let erased = "export function cut(value: unknown): void { if (Array.isArray(value)) value.splice(0, 1); }\n";
    // A record with an erased part goes to a slot of its own type, or of one that may be absent.
    let same = "interface Row { value: unknown; nums: number[] }\nfunction last(rows: Row[]): Row | undefined { return rows[rows.length - 1]; }\nexport function grow(row: Row): void { const found = last([row]); if (found) found.nums.push(1); }\n";
    // A type parameter stands for the type of the list it is given.
    let generic = "interface Item { name: string }\nfunction sum<T>(items: T[], size: (item: T, all: T[]) => number): number { let all = 0; for (const item of items) all += size(item, items); return all; }\nexport function total(items: Item[]): number { return sum(items, (item, every) => item.name.length + every.length); }\n";
    assert!(!is_linked(typed));
    assert!(!is_linked(same));
    assert!(!is_linked(generic));
    // Also where that is a list of erased items, beside typed lists.
    let of_unknown = "function first<T>(items: T[]): T | undefined { return items[0]; }\nexport function read(value: unknown[], nums: number[]): unknown { nums.push(1); return first(value); }\n";
    assert!(!is_linked(of_unknown));
    // The array of a rest parameter is new at each call.
    let rest = "function run(f: (...args: unknown[]) => unknown): unknown { return f(1, 2); }\nconst sizes: number[] = [1];\nexport function add(): unknown { return run((a: unknown) => { sizes.push(2); return a; }); }\n";
    assert!(!is_linked(rest));
    // Also where the function that takes it declares typed items.
    let typed_rest = "const count = (...sizes: number[]): number => sizes.length;\nconst held: unknown = count;\nconsole.log((held as (...sizes: unknown[]) => unknown)(1, 2));\n";
    assert!(!is_linked(typed_rest));
    assert!(!is_linked(erased));
}
