//! Structural views (`crate::structural_views`): which record conversions are
//! planned to share the object, and the Rust the pair is emitted as.

use std::collections::HashSet;

use super::*;
use crate::structural_views::StructuralViews;

/// The optimized MIR of TypeScript `ts`.
fn optimized_mir(ts: &str) -> Option<Mir> {
    let mut ctx = HirCtx::new();
    assert!(to_hir(ts, FileId(0), &mut ctx).is_ok(), "HIR");
    let lowered = smelt_mir::lower_hir(&ctx.krate);
    assert!(lowered.is_ok(), "MIR lowering");
    let mut mir = lowered.ok()?;
    smelt_mir::opt::optimize(&mut mir);
    Some(mir)
}

/// The `Record.property`s of `ts` that may be left holding a value of another
/// type, among the properties `v` and `w` (`crate::stray_storage`).
fn stray_properties(ts: &str) -> Vec<String> {
    let Some(mir) = optimized_mir(ts) else {
        return Vec::new();
    };
    let views = StructuralViews::plan(&mir);
    let strays = stray_storage::StrayPlan::of(&mir, &views);
    let mut found = Vec::new();
    let classes = mir.classes.iter().map(|class| class.name);
    for record in mir.interfaces.iter().map(|shape| shape.name).chain(classes) {
        let fields = structural_views::view_source_fields(&mir, record);
        for field in fields.into_iter().flatten() {
            if strays.stores(record, field.name) {
                let text = |symbol| mir.symbols.get(symbol).unwrap_or("?");
                found.push(format!("{}.{}", text(record), text(field.name)));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The `source -> target` pairs planned for TypeScript `ts`, by source name,
/// sorted, and the reference-record names.
fn planned_views(ts: &str) -> (Vec<String>, Vec<String>) {
    let Some(mir) = optimized_mir(ts) else {
        return (Vec::new(), Vec::new());
    };
    let views = StructuralViews::plan(&mir);
    let name = |symbol| mir.symbols.get(symbol).unwrap_or("?").to_owned();
    let mut pairs = Vec::new();
    for target in &mir.interfaces {
        for source in views.implementors(target.name) {
            pairs.push(format!("{} -> {}", name(*source), name(target.name)));
        }
    }
    pairs.sort();
    let mut references: Vec<String> = classify::reference_classes(&mir, &views)
        .into_iter()
        .map(name)
        .collect();
    references.sort();
    (pairs, references)
}

/// Rule: a record is seen in place only when the records it holds are. `Plant`
/// answers `grow` with a method, which the assignment to `Tall.grow` cannot
/// replace, so `Slim -> Tall` is given up, and with it `Pot -> Vase`. Where
/// `Plant` declares the property, both hold.
#[test]
fn a_record_is_not_a_view_when_the_one_it_holds_is_not() {
    let planned = |grow: &str| {
        planned_views(&format!(
            "interface Slim {{ v: number }}\n\
             interface Tall {{ v: number; grow?: () => void }}\n\
             class Plant {{ v = 1; {grow} }}\n\
             interface Pot {{ inner: Slim }}\n\
             interface Vase {{ inner: Tall }}\n\
             function hold(plant: Plant): Slim {{ return plant; }}\n\
             function pour(pot: Pot): Vase {{ return pot; }}\n\
             const pot: Pot = {{ inner: hold(new Plant()) }};\n\
             const vase = pour(pot);\n\
             vase.inner.grow = () => {{ console.log('mine'); }};\n\
             console.log(pot.inner.v, vase.inner.v);\n"
        ))
        .0
    };
    let holder = "Pot -> Vase".to_owned();
    assert!(planned("grow?: () => void;").contains(&holder));
    let method = planned("grow(): void { this.v += 1; }");
    assert!(!method.contains(&holder), "{method:?}");
}

/// Rule: a shape handed to a slot of another shape that declares a subset of
/// its properties at the same types is a view of it, and both are reference
/// records, although neither is written in the program: the slot holds the
/// caller's object, and what happens to it there is not visible here.
#[test]
fn plans_a_view_for_each_flow_between_shapes_that_share() {
    for (slot, flow) in [
        (
            "interface Named { label: string }",
            "function take(p: Named): string { return p.label; }\nfunction run(): string { const a: Point = { x: 1, label: 'a' }; return take(a); }",
        ),
        (
            "type Named = { label: string; x: number }",
            "function run(): number { const a: Point = { x: 1, label: 'a' }; const b: Named = a; return b.x; }",
        ),
        (
            "interface Named { label: string }",
            "function run(): Named { const a: Point = { x: 1, label: 'a' }; return a; }",
        ),
        (
            "interface Named { label: string }",
            "function take(all: Named[]): number { return all.length; }\nfunction run(): number { const all: Point[] = [{ x: 1, label: 'a' }]; return take(all); }",
        ),
        (
            "interface Named { label: string }",
            "type Holder = { item: Named };\nfunction run(): Holder { const a: Point = { x: 1, label: 'a' }; return { item: a }; }",
        ),
    ] {
        let (pairs, references) = planned_views(&format!(
            "type Point = {{ x: number; label: string }};\n{slot};\n{flow}\n"
        ));
        assert_eq!(pairs, vec!["Point -> Named".to_owned()], "{slot} / {flow}");
        assert!(
            references.contains(&"Point".to_owned()) && references.contains(&"Named".to_owned()),
            "{slot} / {flow}: {references:?}"
        );
    }
}

/// A view converted on to a further view: the record's cell implements every
/// trait it reaches.
#[test]
fn a_record_implements_every_view_it_reaches() {
    let (pairs, _) = planned_views(
        "type Point = { x: number; label: string };\ninterface Named { label: string }\ninterface Titled { label: string }\n\
         function last(p: Titled): string { return p.label; }\nfunction middle(p: Named): string { return last(p); }\n\
         function run(): string { const a: Point = { x: 1, label: 'a' }; return middle(a); }\n",
    );
    assert_eq!(
        pairs,
        vec![
            "Named -> Titled".to_owned(),
            "Point -> Named".to_owned(),
            "Point -> Titled".to_owned(),
        ]
    );
}

/// A slot that declares a property at a WIDER type than the value stores
/// (`number | string`, `unknown`, `x?: number` over `x: number`) is a view
/// whose accessor converts (`structural_views::widens`).
///
/// Corrected requirement: this pair used to be listed below as "not a view"
/// (the field-wise copy was kept, so a write through the slot was lost).
/// TypeScript accepts the conversion and JavaScript has one object, so the
/// slot now views the value; the behaviour is checked against Node by
/// `record_view_copies_cli_tests`.
#[test]
fn a_wider_property_type_plans_a_converting_view() {
    for slot in [
        "type Slot = { x: number | string }",
        "type Slot = { x: unknown }",
        "type Slot = { x?: number }",
    ] {
        let (pairs, _) = planned_views(&format!(
            "type Point = {{ x: number; label: string }};\n{slot};\nfunction take(p: Slot): void {{}}\n\
             function run(): void {{ const a: Point = {{ x: 1, label: 'a' }}; take(a); }}\n"
        ));
        assert_eq!(pairs, vec!["Point -> Slot".to_owned()], "{slot}");
    }
}

/// What a conversion to a slot with an optional property that the value's type
/// does not declare is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// Another object.
    Copy,
    /// The same object, whose property has a type the slot answers.
    View,
    /// The same object, which may hold a value of any type there: the view keeps
    /// it.
    Kept,
}

/// What `source` seen as `target` is in the program `ts`, for the property `b`.
fn slot_of(ts: &str, source: &str, target: &str) -> Option<Slot> {
    let mir = optimized_mir(ts)?;
    let symbol = |name: &str| mir.symbols.lookup_rendered(name, name);
    let (from, to, field) = (symbol(source)?, symbol(target)?, symbol("b")?);
    let views = StructuralViews::plan(&mir);
    let strays = stray_storage::StrayPlan::of(&mir, &views);
    Some(if !views.converts(from, to) {
        Slot::Copy
    } else if strays.may_be_undeclared(to, field) {
        Slot::Kept
    } else {
        Slot::View
    })
}

/// Rule: a slot with an optional property that the value's type does not declare
/// is a view of the value, unless an object *built* or *seen* with the property at
/// a type the slot cannot answer may arrive there: then this one conversion stays
/// a copy, and the others of the program are views still. Where code without the
/// object's type may have given it the property, the view keeps what it holds.
#[test]
fn an_undeclared_optional_property_is_a_view_that_keeps_what_untyped_code_wrote() {
    let mut wrong = Vec::new();
    for (arrival, expected) in [
        // Only objects built without the property, or with it at a fitting type.
        ("use({ a: 1 });", Slot::View),
        ("const o: Text = { a: 1, b: 's' }; use(o);", Slot::View),
        (
            "const o: Both = { a: 1, b: 's' }; const t: Text = o; use(t);",
            Slot::View,
        ),
        // One built with it at another type, whichever way it arrives.
        ("const o: Own = { a: 1, b: 5 }; use(o);", Slot::Copy),
        (
            "const o: Own = { a: 1, b: 5 }; const m: Middle = o; use(m);",
            Slot::Copy,
        ),
        (
            "const all: Own[] = [{ a: 1, b: 5 }]; const bare: Bare[] = all; use(bare[0]!);",
            Slot::Copy,
        ),
        (
            "const o: Own = { a: 1, b: 5 }; const h: Holder = { it: o }; use(h.it);",
            Slot::Copy,
        ),
        // Code that sees the object without its type may add the property.
        ("const o: Bare = { a: 1 }; fill(o); use(o);", Slot::Kept),
        // So may a generic function, which sees it as its type parameter.
        ("const o: Own = { a: 1, b: 5 }; use(hand(o));", Slot::Kept),
        (
            "const o: Bare = { a: 1 }; const d: { [key: string]: unknown } = { o }; (d.o as { b: number }).b = 5; use(o);",
            Slot::Kept,
        ),
        // One that comes from there may have had it all along.
        (
            "const o: Bare = JSON.parse('{\"a\":1,\"b\":5}'); use(o);",
            Slot::Kept,
        ),
        (
            "const w: any = { a: 1, b: 5 }; const o: Bare = w; use(o);",
            Slot::Kept,
        ),
        (
            "const w: unknown = { a: 1, b: 5 }; use(w as Bare);",
            Slot::Kept,
        ),
        (
            "const o: Bare = Object.assign({ a: 0 }, { a: 1, b: 5 }); use(o);",
            Slot::Kept,
        ),
        ("const o: Bare = new Held(1); use(o);", Slot::Copy),
        // A class read as an object is one more, built with its statics.
        ("const o: Bare = Side; use(o);", Slot::View),
        ("const o: Bare = TextSide; use(o);", Slot::View),
        ("const o: Bare = CountSide; use(o);", Slot::Copy),
        ("const o: Bare = MethodSide; use(o);", Slot::Copy),
        // Whatever else the class holds is asked of its class value.
        ("const o: Bare = FixedSide; use(o);", Slot::View),
        ("const o: Bare = GetterSide; use(o);", Slot::View),
        (
            "const o: Bare = Side; const c: Count = Side; c.b = 5; use(o);",
            Slot::Copy,
        ),
        (
            "const o: Bare = Side; const w: any = Side; w.b = 5; use(o);",
            Slot::Kept,
        ),
        // Containers and other ways between the two.
        (
            "const o: Bare = { a: 1 }; const all: unknown[] = []; all.push(o); use(o);",
            Slot::Kept,
        ),
        (
            "const o: Bare = { a: 1 }; const m = new Map<string, unknown>(); m.set('k', o); use(o);",
            Slot::Kept,
        ),
        (
            "const o: Bare = { a: 1 }; try { throw o; } catch (e) { (e as { b: number }).b = 5; } use(o);",
            Slot::Kept,
        ),
        (
            "const o: Bare = { a: 1 }; const h: Loose = { it: 1 }; h.it = o; use(o);",
            Slot::Kept,
        ),
        (
            "const h: Loose = { it: { a: 1, b: 5 } }; use(h.it as Bare);",
            Slot::Kept,
        ),
        // What only passes by an untyped value, or is read, stays shared.
        (
            "const o: Bare = { a: 1 }; const all: Bare[] = []; all.push(o); use(all[0]!);",
            Slot::View,
        ),
        (
            "const o: Bare = { a: 1 }; const m = new Map<string, Bare>([['k', o]]); use(m.get('k')!);",
            Slot::View,
        ),
        (
            "const o: Bare = { a: 1 }; use(o); console.log(JSON.stringify(o), o.a);",
            Slot::View,
        ),
        (
            "const h: Loose = { it: 1 }; const o: Bare = { a: 1 }; use(o); console.log(h.it);",
            Slot::View,
        ),
        // Its keys are read, or its properties copied: nobody else has the object.
        (
            "const o: Bare = { a: 1 }; use(o); console.log(Object.keys(o).join(), 'b' in o);",
            Slot::View,
        ),
        (
            "const o: Bare = { a: 1 }; use(o); console.log({ ...o });",
            Slot::View,
        ),
        (
            "const o: Bare = { a: 1 }; const u: unknown = 'u'; use(o); console.log(u, { ...o }, o);",
            Slot::View,
        ),
        (
            "const o: Bare = { a: 1 }; use(o); console.log(o as unknown);",
            Slot::View,
        ),
        // A property is read, also of a union: that hands on what it holds.
        (
            "const o: Bare = { a: 1 }; const u = pick(o); if (typeof u !== 'number') { const x: unknown = u.it; console.log(x); } use(o);",
            Slot::View,
        ),
        // The copy holds the objects in its properties.
        (
            "const h: Holder = { it: { a: 1 } }; const c = { ...h }; (c.it as { b?: unknown }).b = 5; use(h.it);",
            Slot::Kept,
        ),
        // A literal is made of what it says, written or not.
        (
            "const h: Mixed = { it: { a: 1 }, name: 'n' }; use(h.it);",
            Slot::View,
        ),
        ("use({ a: 1, b: 5 } as Bare);", Slot::Kept),
        // Another view of the object is handed to such code, or widened and written.
        (
            "const o: Bare = { a: 1 }; const t: Same = o; fill(t); use(o);",
            Slot::Kept,
        ),
        (
            "const o: Bare = { a: 1 }; const t: Same = o; const w: Broad = t; w.b = 5; use(o);",
            Slot::View,
        ),
        (
            "const o: Bare = { a: 1 }; const t: Never = o; const w: Count = t; w.b = 5; use(o);",
            Slot::Copy,
        ),
        // Another view may give it at another type.
        (
            "const o: Bare = { a: 1 }; const c: Count = o; c.b = 5; use(o);",
            Slot::Copy,
        ),
    ] {
        let helper = if arrival.contains("hand(") {
            "function hand<T extends Bare>(value: T): Bare { return value; }"
        } else if arrival.contains("pick(") {
            "function pick(value: Bare): { it: string; of: Bare } | { it: number; of: Bare } | number { return { it: 'i', of: value }; }"
        } else if arrival.contains("fill(") {
            "function fill(value: unknown): void { (value as { b: number }).b = 5; }"
        } else {
            ""
        };
        let program = format!(
            "interface Bare {{ a: number }}\ninterface Slot {{ a: number; b?: string }}\n\
             interface Own {{ a: number; b: number }}\ninterface Text {{ a: number; b: string }}\n\
             interface Both {{ a: number; b: string; c?: number }}\ninterface Middle {{ a: number }}\n\
             interface Count {{ a: number; b?: number }}\ninterface Holder {{ it: Bare }}\n\
             interface Loose {{ it: unknown }}\ninterface Mixed {{ it: Bare; name: string }}\n\
             interface Same {{ a: number; b?: string; s?: 1 }}\ninterface Broad {{ a: number; b?: string | number; s?: 1 }}\n\
             interface Never {{ a: number; b?: undefined }}\n\
             class Held {{ b = 5; constructor(public a: number) {{}} }}\n\
             class Side {{ static a = 1; }}\nclass TextSide {{ static a = 1; static b = 's'; }}\n\
             class CountSide {{ static a = 1; static b = 5; }}\n\
             class MethodSide {{ static a = 1; static b(): void {{}} }}\n\
             class FixedSide {{ static a = 1; static readonly b = 's'; }}\n\
             class GetterSide {{ static a = 1; static get b(): string {{ return 's'; }} }}\n\
             function take(s: Slot): void {{ s.a = 2; }}\nfunction use(b: Bare): void {{ take(b); }}\n\
             {helper}\nfunction run(): void {{ {arrival} }}\n"
        );
        let found = slot_of(&program, "Bare", "Slot");
        if found != Some(expected) {
            wrong.push(format!("{expected:?}, not {found:?}: {arrival}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The interfaces, by name, that TypeScript `body` sees the class `Side` through as the
/// class itself.
fn sides_of(body: &str) -> String {
    let Some(mir) = optimized_mir(&format!(
        "interface Count {{ a: number; b?: number }}\ninterface Text {{ a: number; b?: string }}\n\
         interface Named {{ name: string }}\ninterface Made {{ make(): number }}\ninterface Empty {{}}\n\
         class Side {{ static a = 1; static make(): number {{ return 1; }} }}\n\
         function run(): void {{ {body} }}\n"
    )) else {
        return String::new();
    };
    let views = StructuralViews::plan(&mir);
    let mut names: Vec<&str> = mir
        .interfaces
        .iter()
        .filter(|target| !views.static_sides_of(&mir, target.name).is_empty())
        .filter_map(|target| mir.symbols.get(target.name))
        .collect();
    names.sort_unstable();
    names.join(" ")
}

/// A class is itself behind an interface, also one that asks for no static property. Two
/// interfaces that give a property the class lacks different types get a copy each.
#[test]
fn a_class_is_seen_as_itself_where_its_properties_have_one_type() {
    for (body, sides) in [
        ("const c: Count = Side; c.b = 5;", "Count"),
        ("const n: Named = Side; console.log(n.name);", "Named"),
        ("const m: Made = Side; console.log(m.make());", "Made"),
        ("const e: Empty = Side; console.log(typeof e);", ""),
        (
            "const c: Count = Side; const n: Named = Side; c.b = 5; console.log(n.name);",
            "Count Named",
        ),
        (
            "const c: Count = Side; const t: Text = Side; c.b = 5; console.log(t.b);",
            "",
        ),
    ] {
        assert_eq!(sides_of(body), sides, "{body}");
    }
}

/// The cases that the model of this rule answers too (`proofs/src/View.antt`), each
/// as a program: its records, a function for each view between two of them, and
/// one that takes the type from each untyped record.
#[test]
fn a_view_is_decided_as_its_proof_says() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../proofs/cases/views.json"))
            .unwrap_or_default();
    let texts = |value: &serde_json::Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| Some(item.as_str()?.to_owned()))
            .collect()
    };
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases
        .get("cases")
        .and_then(|list| list.as_array())
        .into_iter()
        .flatten()
    {
        let views: Vec<Vec<String>> = case["views"]
            .as_array()
            .into_iter()
            .flatten()
            .map(texts)
            .collect();
        let mut program = String::new();
        for (name, kinds) in case["records"].as_object().into_iter().flatten() {
            // Only an object that nothing else is seen as has to have the property.
            let viewed = views.iter().any(|view| view.last() == Some(name));
            let property = match texts(kinds).join(" | ") {
                none if none.is_empty() => String::new(),
                ty if viewed => format!("; b?: {ty}"),
                ty => format!("; b: {ty}"),
            };
            program.push_str(&format!("interface {name} {{ a: number{property} }}\n"));
        }
        for (index, view) in views.iter().enumerate() {
            let [from, to] = view.as_slice() else {
                continue;
            };
            program.push_str(&format!(
                "export function view{index}(value: {from}): {to} {{ return value; }}\n"
            ));
        }
        for name in texts(&case["untyped"]) {
            program.push_str(&format!(
                "export function loose{name}(value: {name}): unknown {{ return value; }}\n"
            ));
        }
        let asked = texts(&case["asked"]);
        let found = match asked.as_slice() {
            [from, to] => slot_of(&program, from, to),
            _ => None,
        };
        let answer = match found {
            Some(Slot::Copy) => "copy",
            Some(Slot::View) => "view",
            Some(Slot::Kept) => "kept",
            None => "no program",
        };
        answers.insert(answer);
        if case["answer"] != answer {
            wrong.push(format!("{}: {answer}\n{program}", case["name"]));
        }
    }
    assert_eq!(answers, HashSet::from(["copy", "view", "kept"]));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Not a view, so the field-wise conversion is kept: the slot declares a
/// property at a type the stored one does not widen to, or either side is a
/// class or a generic shape. None of these lifts the records.
#[test]
fn a_pair_that_does_not_share_plans_no_view() {
    for (slot, call) in [
        ("type Slot = { x: string }", "take(a)"),
        ("class Slot { x: number = 0; }", "take(a)"),
        ("type Slot<T = number> = { x: T }", "take(a)"),
    ] {
        let (pairs, references) = planned_views(&format!(
            "type Point = {{ x: number; label: string }};\n{slot};\nfunction take(p: Slot): void {{}}\n\
             function run(): void {{ const a: Point = {{ x: 1, label: 'a' }}; {call}; }}\n"
        ));
        assert!(pairs.is_empty(), "{slot}: {pairs:?}");
        assert!(references.is_empty(), "{slot}: {references:?}");
    }
    // The same shape on both sides is no conversion at all.
    let (pairs, references) = planned_views(
        "type Point = { x: number; label: string };\nfunction take(p: Point): number { return p.x; }\n\
         function run(): number { const a: Point = { x: 1, label: 'a' }; return take(a); }\n",
    );
    assert!(
        pairs.is_empty() && references.is_empty(),
        "{pairs:?} {references:?}"
    );
}

/// The emitted pair: the source keeps its concrete cell, the target's handle
/// holds an enum of the records behind it, the conversion is the source's case with
/// the same `Rc`, and a property of the target is reached through its accessors.
#[test]
fn a_view_target_is_an_enum_over_the_source_cell() {
    let source = source_for(
        "type Point = { x: number; label: string };\ninterface Named { label: string }\n\
         function rename(p: Named): void { p.label = '!' + p.label; p.label += '?'; }\n\
         function run(): string { const a: Point = { x: 1, label: 'a' }; rename(a); return a.label; }\n",
    );
    let body = program_body(&source);
    for expected in [
        "struct Point(::std::rc::Rc<::std::cell::RefCell<PointInner>>);",
        "struct Named(NamedSmeltView);",
        "enum NamedSmeltView { Named(::std::rc::Rc<::std::cell::RefCell<NamedInner>>), Point(::std::rc::Rc<::std::cell::RefCell<PointInner>>) }",
        "fn label(&self) -> ::std::cell::Ref<'_, JsString> { match self { Self::Named(smelt_viewed) => ",
        "fn label_mut(&self) -> ::std::cell::RefMut<'_, JsString> { match self { Self::Named(smelt_viewed) => ",
        "rename(&Named(NamedSmeltView::Point(a.0.clone())))",
        "(*p.0.label_mut()) = ",
        "smelt_text!(\"!\").clone() + &(*p.0.label())",
        "(*p.0.label_mut()).push_str(",
    ] {
        assert!(body.contains(expected), "missing `{expected}`:\n{body}");
    }
    // No conversion builds a second `Named` cell from the point's fields.
    assert!(
        !body.contains("NamedInner { label: smelt_struct_value"),
        "the conversion copies:\n{body}"
    );
    // Typed code on the source still reads its own cell directly.
    assert!(
        rust_fn(&source, "run").contains("a.0.borrow().label"),
        "{body}"
    );
}

/// A loop that only reads fields through a view borrows the list's elements. One that
/// may run code of the program holds the element, because that code can change the list.
#[test]
fn a_loop_over_views_borrows_the_element_it_reads() {
    let source = source_for(
        "interface Priced { cost: number; half(): number }\n\
         class Good { cost: number; constructor(cost: number) { this.cost = cost; } half(): number { return this.cost / 2; } }\n\
         function costs(views: Priced[]): number { let total = 0; for (const view of views) total += view.cost; return total; }\n\
         function halves(views: Priced[]): number { let total = 0; for (const view of views) total += view.half(); return total; }\n\
         function run(): number { const good = new Good(4); const views: Priced[] = [good]; good.cost = 6; return costs(views) + halves(views); }\n",
    );
    let body = program_body(&source);
    assert!(body.contains("enum PricedSmeltView {"), "{body}");
    let (costs, halves) = (rust_fn(&source, "costs"), rust_fn(&source, "halves"));
    assert!(
        costs.contains("view) in views.borrow().iter()") && !costs.contains("].clone()"),
        "{costs}"
    );
    assert!(halves.contains("].clone()"), "{halves}");
}

/// An instance of a class with subclasses is a case of its own class: which cell it has
/// is a question for the hierarchy, and the list of cases stays closed.
#[test]
fn a_view_of_a_hierarchy_has_a_case_for_each_class() {
    let source = source_for(
        "interface Named { name: string }\n\
         class Animal { name: string; constructor(name: string) { this.name = name; } sound(): string { return ''; } }\n\
         class Dog extends Animal { sound(): string { return 'woof'; } }\n\
         function rename(n: Named): void { n.name = 'x'; }\n\
         function run(which: boolean): string { const a: Animal = which ? new Dog('a') : new Animal('b'); rename(a); return a.name + a.sound(); }\n",
    );
    let body = program_body(&source);
    let cases = body
        .split_once("enum NamedSmeltView {")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map_or("", |(cases, _)| cases);
    for cell in ["RefCell<AnimalInner>", "RefCell<DogInner>"] {
        assert!(cases.contains(cell), "no case of `{cell}`:\n{body}");
    }
    assert!(!body.contains("dyn NamedSmeltView"), "{body}");
}

/// A generic record is a view target at the arguments the source's own
/// properties give it: one `impl` for the pair, however many calls convert
/// between the two.
#[test]
fn a_generic_record_is_seen_at_the_sources_own_arguments() {
    let source = source_for(
        "interface Slot<T> { v?: T }\ninterface Num { v?: number }\n\
         function put<T>(o: Slot<T>, next: T): void { o.v = next; }\n\
         function swap<A, B>(a: Slot<A>, b: Slot<B>, x: A, y: B): void { a.v = x; b.v = y; }\n\
         function run(): number | undefined { const n: Num = { v: 1 }; put(n, 2); put(n, 3); swap(n, n, 4, 5); return n.v; }\n",
    );
    let body = program_body(&source);
    assert_eq!(
        body.matches("SlotSmeltView<f64> for ::std::cell::RefCell<NumInner>")
            .count(),
        1,
        "{body}"
    );
    assert!(
        body.contains("put(&Slot::<f64>(n.0.clone()), 2.0)"),
        "{body}"
    );
    assert!(
        !body.contains("SlotInner { v: smelt_struct_value"),
        "a call copies the record:\n{body}"
    );
}

/// The field `held` of a generic record declared `field`, as the program stores
/// it, and the function that reads it at `instance`. `rest` is more program.
fn union_field(field: &str, instance: &str, rest: &str) -> (String, String) {
    let source = source_for(&format!(
        "interface Box<T> {{ v: T }}\ninterface Dog {{ age: number }}\n\
         interface Cell<T> {{ held: {field} }}\n{rest}\n\
         function write(b: Box<number>, d: Dog): void {{ b.v = 2; d.age = 3; }}\n\
         function read(c: Cell<{instance}>): unknown {{ const held = c.held; return held; }}\n"
    ));
    let read = rust_fn(&source, "read");
    (source, read)
}

/// A union field of a generic record is the generic enum, and a read of it at
/// the instance converts nothing.
#[test]
fn a_union_field_is_stored_in_the_generic_enum() {
    for (field, instance) in [
        ("T | string", "number"),
        ("T | string", "Dog"),
        ("T | string", "number[]"),
        ("T | string", "Box<number>"),
        ("T | string", "Map<string, number>"),
        ("T | string", "Set<number>"),
        ("T | string", "Record<string, number>"),
        ("T[] | string", "number"),
        ("(T | string)[]", "number"),
        ("Box<T> | Map<string, T>", "number"),
        ("T | Map<string, T>", "number"),
        ("T | Box<number>", "string"),
    ] {
        let (source, read) = union_field(field, instance, "");
        assert!(
            source.contains("held: SmeltUnion") || source.contains("held: SmeltList<SmeltUnion"),
            "`{field}` at `{instance}`:\n{source}"
        );
        assert!(
            !read.contains("from_smelt_unknown(") && !read.contains("smelt_typed_array_list("),
            "`{field}` at `{instance}`:\n{read}"
        );
    }
}

/// No instance holds a bare function, which has none of the conversions a type
/// argument needs (`crate::function_arguments`): the record is the instance at
/// `unknown`, and its union the generic enum at `unknown`. What the program
/// prints is the parity fixture `function_type_argument_unions`.
#[test]
fn a_union_field_at_a_function_is_the_instance_at_unknown() {
    let (source, read) = union_field("T | string", "() => number", "");
    assert!(source.contains("held: SmeltUnion"), "{source}");
    assert!(read.contains("c: &Cell<SmeltUnknown>"), "{read}");
}

/// A union field that stays erased, because the program also has the record at
/// `unknown`, where the union dissolves, is read at the instance's type only
/// where every arm stays the object that was stored: a primitive, a record
/// without type parameters, a list. A generic record, a `Map`, a `Set`, a
/// dictionary and a function would be built anew for a reader that is generic
/// itself, whether the declaration names them or the instance brings them. A list
/// of such a union would be a copy once the typed list it came from is gone.
#[test]
fn an_erased_union_field_is_converted_only_where_it_stays_one_object() {
    let converts = |field: &str, instance: &str| {
        let (source, read) = union_field(
            field,
            instance,
            "function any(c: Cell<unknown>): unknown { return c.held; }",
        );
        assert!(
            source.contains("held: SmeltUnknown,")
                || source.contains("held: SmeltList<SmeltUnknown>,"),
            "{field}:\n{source}"
        );
        read.contains("from_smelt_unknown(") || read.contains("smelt_typed_array_list(")
    };
    for (field, instance) in [
        ("T | string", "number"),
        ("T | string", "Dog"),
        ("T | string", "number[]"),
    ] {
        assert!(converts(field, instance), "`{field}` at `{instance}`");
    }
    for (field, instance) in [
        ("(T | string)[]", "number"),
        ("T | Map<string, T>", "number"),
        ("T | Box<number>", "string"),
        ("T | string", "Box<number>"),
        ("T | string", "Box<number>[]"),
        ("T | string", "Map<string, number>"),
        ("T | string", "Set<number>"),
        ("T | string", "Record<string, number>"),
    ] {
        assert!(!converts(field, instance), "`{field}` at `{instance}`");
    }
}

/// Rule: a property may hold a value of another type when a view declares it
/// wider AND the program writes or deletes it through that view. A view that
/// only reads, or a write at the property's own type, leaves the record with
/// no trace of it.
#[test]
fn a_property_strays_when_a_wider_view_writes_it() {
    let program = |rest: &str| {
        format!(
            "interface Num {{ v: number; w: string }}\n{rest}\n\
             function run(): number {{ const n: Num = {{ v: 1, w: 'w' }}; take(n); return n.v; }}\n"
        )
    };
    for (rest, expected) in [
        (
            "interface Wide { v: number | string }\nfunction take(o: Wide): void { o.v = 's'; }",
            vec!["Num.v"],
        ),
        (
            "interface Wide { v?: number }\nfunction take(o: Wide): void { delete o.v; }",
            vec!["Num.v"],
        ),
        (
            "interface Wide { v: number | string }\nfunction take(o: Wide): string { return typeof o.v; }",
            vec![],
        ),
        (
            "interface Same { v: number }\nfunction take(o: Same): void { o.v = 2; }",
            vec![],
        ),
        (
            "interface Wide { v: number | string; w: string }\nfunction take(o: Wide): void { o.w = 's'; }",
            vec![],
        ),
    ] {
        assert_eq!(stray_properties(&program(rest)), expected, "{rest}");
    }
}

/// Rule: a property whose type is only an absence may hold a value when an
/// operation handles its record beside an erased value, at any depth and in
/// either direction, or through a generic function that converts one. A record the
/// erased value does not reach has no trace of it, though the program has one.
#[test]
fn an_absent_property_strays_when_an_erased_value_reaches_its_record() {
    let program = |rest: &str| {
        format!(
            "interface Done {{ n: number; v?: undefined }}\ninterface Cut {{ n: number; w: null }}\n\
             interface Holder {{ list: Done[] }}\n{rest}\n"
        )
    };
    for (rest, expected) in [
        (
            "function run(u: any): number { const d: Done = u; return d.n; }",
            vec!["Done.v"],
        ),
        // An asserted object is read where it is: no `Done` is made of it.
        (
            "function run(u: unknown): number { const d = u as Done; return d.n; }",
            vec![],
        ),
        (
            "function run(u: any): number { const c: Cut = u; return c.n; }",
            vec!["Cut.w"],
        ),
        (
            "function run(u: any): number { const h: Holder = u; return h.list.length; }",
            vec!["Done.v"],
        ),
        (
            "function run(u: any): number { const c: Done | Cut = u; return c.n; }",
            vec!["Cut.w", "Done.v"],
        ),
        (
            "function set(o: any): void { o.v = 1; }\nfunction run(d: Done): number { set(d); return d.n; }",
            vec!["Done.v"],
        ),
        (
            "function like<T>(u: unknown, _shape: T): T { return u as T; }\nfunction run(u: unknown, d: Done): number { return like(u, d).n; }",
            vec!["Done.v"],
        ),
        (
            "function run(d: Done, u: unknown): number { return typeof u === 'string' ? d.n : 0; }",
            vec![],
        ),
        (
            "interface Next { n: number; v: unknown }\nfunction run(d: Done | Next): unknown { return d.v; }",
            vec![],
        ),
    ] {
        assert_eq!(stray_properties(&program(rest)), expected, "{rest}");
    }
}

/// Rule: a use of a property that may hold what its type cannot reads it, also
/// where the type alone answers the question; and a value written to it through an
/// erased view is refused by the field and kept on the object.
///
/// Expectation corrected 2026-12 (#714): it pinned the typed read, which throws.
/// Any value is true or false, so the test reads what is held, as Node does.
#[test]
fn a_stray_absence_is_read_by_a_test_and_refused_by_the_field() {
    let source = source_for(
        "interface Done { n: number; v?: undefined }\n\
         function test(u: any): number { const d: Done = u; return d.v ? 1 : 2; }\n",
    );
    let test = rust_fn(&source, "test");
    assert!(
        test.contains("smelt_get_unknown_field(") && test.contains("\"v\""),
        "{test}"
    );
    assert!(
        source.contains("if !matches!(value, SmeltUnknown::Undefined) { return Err(value); }"),
        "{source}"
    );
}

/// The same rule for `===` and `??`: the types answer them, so the read is there
/// only for a property that may hold what its type cannot.
///
/// Expectation corrected 2026-12 (#714): `===` takes any value, so it reads what is
/// held instead of throwing. What `??` answers needs the declared type. An object
/// that keeps nothing is not read at all for `===`: its type answers.
#[test]
fn an_equality_and_a_fallback_read_a_stray_absence() {
    let program = |setup: &str| {
        source_for(&format!(
            "interface Done {{ n: number; v?: undefined; w: null }}\n\
             function strict(d: Done): boolean {{ return d.w === null; }}\n\
             function fallback(d: Done): number {{ return d.v ?? 3; }}\n\
             function chained(d: Done, m: number | undefined): number {{ return m ?? d.v ?? 4; }}\n\
             function kept(d: Done, m: number | undefined): number | null {{ return m ?? d.w; }}\n{setup}\n"
        ))
    };
    let reads = |source: &str| {
        ["strict", "fallback", "chained", "kept"]
            .map(|name| rust_fn(source, name).contains("smelt_typed_read("))
    };
    let stray = program("function open(u: any): Done { const d: Done = u; return d; }");
    assert_eq!(reads(&stray), [false, true, true, true], "{stray}");
    let strict = rust_fn(&stray, "strict");
    assert!(strict.contains("smelt_get_unknown_field("), "{strict}");
    assert!(strict.contains("smelt_property_kept("), "{strict}");
    let typed = program("function open(n: number): Done { return { n, w: null }; }");
    assert_eq!(reads(&typed), [false; 4], "{typed}");
    assert!(
        rust_fn(&typed, "fallback").contains("3.0"),
        "the fallback is the answer: {typed}"
    );
}

/// A use that only looks at such a property reads it in the object's cell, as
/// it does any other. The check that may throw stays where the program reads,
/// so a property read before other code runs is still copied there.
#[test]
fn a_stray_property_is_looked_at_in_its_cell() {
    let source = source_for(
        "interface Named { label: string }\n\
         function rename(n: any, value: any): void { n.label = value; }\n\
         function size(n: Named): number { return n.label.length; }\n\
         function late(n: Named): number { const own = n.label; console.log(1); return own.length; }\n\
         function run(): void { const n: Named = { label: \"a\" }; rename(n, 1); size(n); late(n); }\n",
    );
    let size = rust_fn(&source, "size");
    assert!(size.contains("smelt_typed_read("), "{size}");
    assert!(!size.contains(".clone()"), "{size}");
    let late = rust_fn(&source, "late");
    let read = late.find("smelt_typed_read(");
    assert!(read.is_some() && read < late.find("println!"), "{late}");
}

/// A class's objects may be read at any type of its hierarchy, so a property
/// one of them may leave stray is one in all of them.
#[test]
fn a_stray_property_of_a_class_is_one_of_its_hierarchy() {
    assert_eq!(
        stray_properties(
            "class Pt { v = 1; }\nclass Sub extends Pt { w = 's'; }\ninterface Wide { v: number | string }\n\
             function take(o: Wide): void { o.v = 's'; }\n\
             function run(): number { const s = new Sub(); take(s); return s.v; }\n"
        ),
        vec!["Pt.v", "Sub.v"]
    );
}

/// The shared cases of `proofs/cases/seen.json`, which `AnTT` runs on the model that
/// `proofs/src/Seen.antt` proves: `seen_as` answers each as the model does.
#[test]
fn the_records_seen_in_place_are_those_of_the_shared_cases() -> Result<(), String> {
    use smelt_hir::TypeId;
    use smelt_hir::record_views::{Slot, seen_as};
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/seen.json"
    ));
    let file: serde_json::Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let cases = file
        .get("cases")
        .and_then(|cases| cases.as_array())
        .ok_or("no cases")?;
    for case in cases {
        let mut names: Vec<&str> = Vec::new();
        let mut number = |value| -> Result<TypeId, String> {
            let name = serde_json::Value::as_str(value).ok_or("a type has no name")?;
            let at = names.iter().position(|known| *known == name);
            let index = at.unwrap_or(names.len());
            if at.is_none() {
                names.push(name);
            }
            Ok(TypeId(
                u32::try_from(index).map_err(|error| error.to_string())?,
            ))
        };
        let Some([from, to]) = case["pair"].as_array().map(Vec::as_slice) else {
            return Err("a case has no pair".to_owned());
        };
        let pair = (number(from)?, number(to)?);
        let mut table = Vec::new();
        for entry in case["table"].as_array().ok_or("no table")? {
            let Some([own, seen, by]) = entry.as_array().map(Vec::as_slice) else {
                return Err("a row has no three parts".to_owned());
            };
            let slot = match by.as_str() {
                Some("stored") => Slot::Stored,
                Some("apart") => Slot::Apart,
                Some(other) => return Err(format!("unknown slot {other}")),
                None => {
                    let Some([inner, wanted]) = by.as_array().map(Vec::as_slice) else {
                        return Err("a nested slot has no pair".to_owned());
                    };
                    Slot::Nested(number(inner)?, number(wanted)?)
                }
            };
            table.push(((number(own)?, number(seen)?), slot));
        }
        let viewed = seen_as(pair, |asked| {
            let held = table.iter().filter(|(owner, _)| *owner == asked);
            Some(held.map(|(_, slot)| *slot).collect())
        });
        let answer = if viewed.is_some() { "viewed" } else { "copied" };
        if case["answer"].as_str() != Some(answer) {
            return Err(format!("{}: {answer}", case["name"]));
        }
    }
    Ok(())
}

/// A generic record can hold itself at ever larger type arguments. The question ends
/// there too, and such an object is converted.
#[test]
fn pairs_without_an_end_are_given_up() {
    use smelt_hir::TypeId;
    use smelt_hir::record_views::{Slot, seen_as};
    let mut asked = 0_u32;
    let seen = seen_as((TypeId(0), TypeId(0)), |(held, _)| {
        asked = asked.saturating_add(1);
        let next = TypeId(held.0.saturating_add(1));
        Some(vec![Slot::Nested(next, next)])
    });
    assert_eq!((seen, asked), (None, 64));
}

/// An instance is seen in place wherever its class answers a property by a getter,
/// also when a subclass overrides that or adds a method the base lacks. An
/// interface with methods alone holds nothing to be out of date and keeps a record
/// of bound methods; so does one whose method the program assigns.
#[test]
fn an_instance_with_a_getter_is_seen_in_place() {
    let class = "class Square { constructor(public side: number) {} get area() { return this.side; } get growth(): () => number { return () => 1; } grow() { this.side += 1; } }\n\
                 class Named extends Square { get area() { return 0; } describe() { return 'n'; } }\n";
    for (slot, uses, expected) in [
        (
            "{ area: number }",
            "",
            &["Named -> Slot", "Square -> Slot"][..],
        ),
        (
            "{ side: number; grow(): void; describe?(): string }",
            "",
            &["Named -> Slot", "Square -> Slot"],
        ),
        (
            "{ growth: () => number }",
            "",
            &["Named -> Slot", "Square -> Slot"],
        ),
        ("{ grow(): void }", "", &[]),
        (
            "{ side: number; grow(): void }",
            "export function mute(s: Slot): void { s.grow = () => {}; }\n",
            &[],
        ),
    ] {
        let (pairs, _) = planned_views(&format!(
            "interface Slot {slot}\n{class}{uses}export function see(s: Square): Slot {{ return s; }}\n"
        ));
        assert_eq!(pairs, expected, "{slot}");
    }
}

/// A method called through a view runs on the instance at once: no function value
/// is made for the call.
#[test]
fn a_method_called_through_a_view_makes_no_closure() {
    let source = source_for(
        "interface Slot { side: number; grow(by: number): number }\n\
         class Square { constructor(public side: number) {} grow(by: number): number { this.side += by; return this.side; } }\n\
         export function see(s: Square): Slot { return s; }\n\
         export function call(s: Slot): number { return s.grow(2); }\n\
         export function pass(s: Slot): (by: number) => number { return s.grow; }\n",
    );
    let body = |name: &str| {
        let start = source.find(&format!("fn {name}(")).unwrap_or_default();
        let rest = source.get(start..).unwrap_or_default();
        rest.get(..rest.find("\n}").unwrap_or(rest.len()))
            .unwrap_or_default()
            .to_owned()
    };
    assert!(body("call").contains(".grow_call(2.0)"), "{}", body("call"));
    assert!(body("pass").contains(".grow()"), "{}", body("pass"));
    assert!(
        source.contains(
            "let smelt_method_receiver = Square(smelt_viewed); smelt_method_receiver.grow("
        ) || source.contains(
            "let mut smelt_method_receiver = Square(smelt_viewed); smelt_method_receiver.grow("
        ),
        "{source}"
    );
}

/// A property a getter, a method or a nested record answers needs the typed guards
/// alone, not the erased runtime; one stored at a narrower type needs its checked
/// store.
#[test]
fn a_view_that_erases_nothing_carries_no_erased_runtime() {
    for (slot, carries) in [
        ("{ area: number }", false),
        ("{ side: number; grow(): number }", false),
        ("{ next?: Slot }", false),
        ("{ side: number | string }", true),
    ] {
        let source = source_for(&format!(
            "interface Slot {slot}\n\
             class Square {{ next?: Square; constructor(public side: number) {{}} get area(): number {{ return this.side; }} grow(): number {{ this.side += 1; return this.side; }} }}\n\
             const square = new Square(2);\nconst seen: Slot = square;\nsquare.grow();\nconsole.log(seen === square);\n",
        ));
        assert!(source.contains("enum SlotSmeltView"), "{slot}: {source}");
        assert_eq!(
            source.contains("enum SmeltUnknown"),
            carries,
            "{slot}: {source}"
        );
    }
}

/// Only a property that a wider view of its object writes is read as it is held:
/// where the views have the same type, or there is none, the type answers `typeof`
/// and the object is never erased.
#[test]
fn a_record_no_wider_view_writes_is_read_by_its_type() {
    let reader = |views: &str| {
        let source = source_for(&format!(
            "interface Own {{ count: number; tag: string }}\n{views}\
             export function read(o: Own): string {{ const any: unknown = o.count; return `${{o.count}} ${{typeof o.count}} ${{o.count === 1}} ${{String(any)}}` + (o.tag ? 1 : 2); }}\n\
             export const own: Own = {{ count: 1, tag: \"a\" }};\n",
        ));
        let start = source.find("fn read(").unwrap_or_default();
        let rest = source.get(start..).unwrap_or_default();
        rest.get(..rest.find("\n}").unwrap_or(rest.len()))
            .unwrap_or_default()
            .to_owned()
    };
    let writes = |view: &str, value: &str| {
        format!(
            "interface Seen {view}\n\
             export function write(s: Seen): void {{ s.count = {value}; }}\n\
             export function pass(o: Own): void {{ write(o); }}\n"
        )
    };
    for narrow in [reader(""), reader(&writes("{ count: number }", "2"))] {
        assert!(narrow.contains("\"number\""), "{narrow}");
        assert!(!narrow.contains("smelt_get_unknown_field("), "{narrow}");
    }
    let written = reader(&writes("{ count: number | string }", "\"two\""));
    // The type answers `typeof` only for an object that keeps nothing.
    assert!(written.contains("smelt_typeof("), "{written}");
    assert!(written.contains("smelt_property_kept("), "{written}");
    assert!(written.contains("smelt_get_unknown_field("), "{written}");
}

/// Rule (#714): a use of a scalar property of an object that keeps nothing is what it
/// is for a record no wider view writes. The erased view is made only where the object
/// was found to keep a value.
#[test]
fn an_object_that_keeps_nothing_is_not_erased() {
    let source = source_for(
        "interface Own { count: number; tag: string }\n\
         interface Seen { count: number | string; tag: string }\n\
         export function write(s: Seen): void { s.count = \"two\"; }\n\
         export function pass(o: Own): void { write(o); }\n\
         export function equal(o: Own): boolean { return o.count === 3; }\n\
         export function text(o: Own): string { return String(o.count); }\n\
         export function truth(o: Own): number { return o.count ? 1 : 2; }\n\
         export function kind(o: Own): string { return typeof o.count; }\n\
         export function chained(o: Own | undefined): boolean { return o?.count === 3; }\n",
    );
    for name in ["equal", "text", "truth", "kind", "chained"] {
        let body = rust_fn(&source, name);
        let (before, branches) = body
            .split_once("\n} else {\n")
            .unwrap_or((&body, "no branch"));
        let plain = branches.split("\n}").next().unwrap_or_default();
        assert!(before.contains("smelt_property_kept("), "{name}: {body}");
        assert!(
            before.contains("smelt_get_unknown_field("),
            "{name}: {body}"
        );
        assert!(!plain.contains("into_smelt_unknown("), "{name}: {body}");
        assert!(
            !plain.contains("smelt_get_unknown_field("),
            "{name}: {body}"
        );
        // The chain's value has to be `undefined` too.
        assert_eq!(
            plain.contains("SmeltUnknown"),
            name == "chained",
            "{name}: {body}"
        );
    }
}
