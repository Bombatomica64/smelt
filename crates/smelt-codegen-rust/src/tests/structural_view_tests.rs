//! Structural views (`crate::structural_views`): which record conversions are
//! planned to share the object, and the Rust the pair is emitted as.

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
    let mut references: Vec<String> = classify::reference_classes(&mir)
        .into_iter()
        .map(name)
        .collect();
    references.sort();
    (pairs, references)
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

/// Rule: a slot with an optional property that the value's type does not declare
/// is a view of the value, unless an object that holds the property at a type
/// the slot cannot answer may arrive there: then this one conversion stays a
/// copy, and the others of the program are views still.
#[test]
fn an_undeclared_optional_property_is_a_view_unless_an_object_may_hide_one() {
    let mut wrong = Vec::new();
    for (arrival, shared) in [
        // Only objects built without the property, or with it at a fitting type.
        ("use({ a: 1 });", true),
        ("const o: Text = { a: 1, b: 's' }; use(o);", true),
        (
            "const o: Both = { a: 1, b: 's' }; const t: Text = o; use(t);",
            true,
        ),
        // One built with it at another type, whichever way it arrives.
        ("const o: Own = { a: 1, b: 5 }; use(o);", false),
        (
            "const o: Own = { a: 1, b: 5 }; const m: Middle = o; use(m);",
            false,
        ),
        (
            "const all: Own[] = [{ a: 1, b: 5 }]; const bare: Bare[] = all; use(bare[0]!);",
            false,
        ),
        (
            "const o: Own = { a: 1, b: 5 }; const h: Holder = { it: o }; use(h.it);",
            false,
        ),
        ("const o: Own = { a: 1, b: 5 }; use(hand(o));", false),
        // Code that sees the object without its type may add the property.
        ("const o: Bare = { a: 1 }; fill(o); use(o);", false),
        (
            "const o: Bare = { a: 1 }; const d: { [key: string]: unknown } = { o }; (d.o as { b: number }).b = 5; use(o);",
            false,
        ),
        // One that comes from there may have had it all along.
        (
            "const o: Bare = JSON.parse('{\"a\":1,\"b\":5}'); use(o);",
            false,
        ),
        (
            "const w: any = { a: 1, b: 5 }; const o: Bare = w; use(o);",
            false,
        ),
        ("const w: unknown = { a: 1, b: 5 }; use(w as Bare);", false),
        (
            "const o: Bare = Object.assign({ a: 0 }, { a: 1, b: 5 }); use(o);",
            false,
        ),
        ("const o: Bare = new Held(1); use(o);", false),
        // Containers and other ways between the two.
        (
            "const o: Bare = { a: 1 }; const all: unknown[] = []; all.push(o); use(o);",
            false,
        ),
        (
            "const o: Bare = { a: 1 }; const m = new Map<string, unknown>(); m.set('k', o); use(o);",
            false,
        ),
        (
            "const o: Bare = { a: 1 }; try { throw o; } catch (e) { (e as { b: number }).b = 5; } use(o);",
            false,
        ),
        (
            "const o: Bare = { a: 1 }; const h: Loose = { it: 1 }; h.it = o; use(o);",
            false,
        ),
        (
            "const h: Loose = { it: { a: 1, b: 5 } }; use(h.it as Bare);",
            false,
        ),
        // What only passes by an untyped value, or is read, stays shared.
        (
            "const o: Bare = { a: 1 }; const all: Bare[] = []; all.push(o); use(all[0]!);",
            true,
        ),
        (
            "const o: Bare = { a: 1 }; const m = new Map<string, Bare>([['k', o]]); use(m.get('k')!);",
            true,
        ),
        (
            "const o: Bare = { a: 1 }; use(o); console.log(JSON.stringify(o), o.a);",
            true,
        ),
        (
            "const h: Loose = { it: 1 }; const o: Bare = { a: 1 }; use(o); console.log(h.it);",
            true,
        ),
        // Another view may give it at another type.
        (
            "const o: Bare = { a: 1 }; const c: Count = o; c.b = 5; use(o);",
            false,
        ),
    ] {
        let helper = if arrival.contains("hand(") {
            "function hand<T extends Bare>(value: T): Bare { return value; }"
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
             interface Loose {{ it: unknown }}\n\
             class Held {{ b = 5; constructor(public a: number) {{}} }}\n\
             function take(s: Slot): void {{ s.a = 2; }}\nfunction use(b: Bare): void {{ take(b); }}\n\
             {helper}\nfunction run(): void {{ {arrival} }}\n"
        );
        let (pairs, _) = planned_views(&program);
        if pairs.contains(&"Bare -> Slot".to_owned()) != shared {
            wrong.push(format!("shared should be {shared}: {arrival} {pairs:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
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
/// holds the view trait object, the conversion unsizes the same `Rc`, and a
/// property of the target is reached through its accessors.
#[test]
fn a_view_target_is_a_trait_object_over_the_source_cell() {
    let source = source_for(
        "type Point = { x: number; label: string };\ninterface Named { label: string }\n\
         function rename(p: Named): void { p.label = p.label + '!'; }\n\
         function run(): string { const a: Point = { x: 1, label: 'a' }; rename(a); return a.label; }\n",
    );
    let body = program_body(&source);
    for expected in [
        "struct Point(::std::rc::Rc<::std::cell::RefCell<PointInner>>);",
        "struct Named(::std::rc::Rc<dyn NamedSmeltView>);",
        "fn label(&self) -> ::std::cell::Ref<'_, JsString>;",
        "fn label_mut(&self) -> ::std::cell::RefMut<'_, JsString>;",
        "impl NamedSmeltView for ::std::cell::RefCell<NamedInner>",
        "impl NamedSmeltView for ::std::cell::RefCell<PointInner>",
        "rename(Named(a.clone().0.clone()))",
        "(*p.0.label_mut()) = ",
        "(*p.0.label()).clone()",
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
        body.contains("put(Slot::<f64>(n.clone().0.clone()), 2.0)"),
        "{body}"
    );
    assert!(
        !body.contains("SlotInner { v: smelt_struct_value"),
        "a call copies the record:\n{body}"
    );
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
