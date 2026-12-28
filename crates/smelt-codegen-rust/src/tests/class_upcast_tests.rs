//! Which subclasses `crate::class_upcasts` finds in a slot of an ancestor that
//! cannot hold them, one position at a time.

use super::*;
use crate::class_upcasts::lossy_upcasts;

/// The TypeScript program every position is tried in: `B` has a field `A` lacks,
/// and nothing but `body` makes either a reference class.
fn upcasts_in(body: &str) -> Vec<String> {
    let program = format!(
        r"
class A {{ constructor(readonly n: number) {{}} }}
class B extends A {{ constructor(n: number, readonly m: number) {{ super(n); }} }}
class Box<T> {{ constructor(readonly value: T) {{}} }}
class Stack<T> {{ readonly items: T[] = []; push(value: T): void {{ this.items.push(value); }} }}
class Pile<U> extends Stack<U> {{}}
class Holder {{ constructor(readonly held: A) {{}} }}
function takes(value: A): number {{ return value.n; }}
function made(): B {{ return new B(1, 2); }}
function same<T>(value: T): T {{ return value; }}
{body}
"
    );
    let mut ctx = HirCtx::new();
    assert!(to_hir(&program, FileId(0), &mut ctx).is_ok(), "HIR: {body}");
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering: {body}");
    };
    smelt_mir::opt::optimize(&mut mir);
    let mut names: Vec<String> = lossy_upcasts(&mir)
        .into_iter()
        .map(|symbol| mir.symbols.get(symbol).unwrap_or("?").to_owned())
        .collect();
    names.sort();
    names
}

/// Every position a `B` can reach a slot of `A` through.
#[test]
fn a_subclass_is_found_in_every_kind_of_ancestor_slot() {
    for body in [
        "function f(): A { const a: A = made(); return new A(a.n); }",
        "function f(): number { return takes(made()); }",
        "function f(): A { return made(); }",
        "function f(): Holder { return new Holder(made()); }",
        "function f(): A[] { return [made()]; }",
        "function f(items: A[]): void { items.push(made()); }",
        "function f(items: A[]): void { items[0] = made(); }",
        "function f(items: A[], more: B[]): void { items.push(...more); }",
        "function f(more: B[]): A[] { return more; }",
        "function f(items: Map<string, A>): void { items.set('a', made()); }",
        "function f(items: Set<A>): void { items.add(made()); }",
        "function f(): [A, number] { return [made(), 1]; }",
        "function f(): { part: A } { return { part: made() }; }",
        "interface Part { part: A }\nfunction f(): Part { return { part: made() }; }",
        "function f(held: { part: B }): Record<string, A> { return held; }",
        "function f(a: A | undefined): A { return a ?? made(); }",
        "function f(): A | string { return made(); }",
        "function f(): () => A { return made; }",
        "function f(read: (b: B) => number): number { return read(made()); }\nfunction g(): number { return f(takes); }",
        "function f(more: B[]): number[] { return more.map(takes); }",
        "function f(): Box<A> { return new Box<A>(made()); }",
        "function f(stack: Stack<A>): void { stack.push(made()); }",
        "function f(pile: Pile<A>): void { pile.push(made()); }",
        "function* f(): Generator<A> { yield made(); }",
        "async function f(): Promise<A> { return made(); }",
        "let kept: A = new A(1);\nfunction f(): void { kept = made(); }",
    ] {
        assert_eq!(upcasts_in(body), ["B"], "{body}");
    }
}

/// A `B` that only ever meets slots of its own class stays by value, and so
/// does one beside an `A`, or one whose inherited method is called.
#[test]
fn a_subclass_no_ancestor_slot_takes_is_not_found() {
    for body in [
        "function f(): B { const b: B = made(); return b; }",
        "function f(items: B[]): void { items.push(made()); }",
        "function f(items: A[]): B[] { return items.map((item) => new B(item.n, 1)); }",
        "function f(a: A): [A, B] { return [a, made()]; }",
        "function f(a: A | B): A | B { return a; }\nfunction g(): A | B { return f(made()); }",
        "function f(stack: Stack<B>): void { stack.push(made()); }",
        "function f(): Box<B> { return new Box<B>(made()); }",
        "function f(): B { return same<B>(made()); }",
        "class C extends A { constructor() { super(1); } }\nfunction f(): A { return new C(); }",
        "class P { constructor(readonly n: number) {} twice(): number { return this.n * 2; } }\nclass Q extends P { constructor(readonly m: number) { super(m); } }\nfunction f(): number { return new Q(1).twice(); }",
    ] {
        assert_eq!(upcasts_in(body), Vec::<String>::new(), "{body}");
    }
}

/// `this` in a base method is the subclass's instance.
#[test]
fn a_receiver_its_base_method_hands_on_is_found() {
    let found = upcasts_in(
        "class P { constructor(readonly n: number) {} listed(): P[] { return [this]; } }
class Q extends P { constructor(readonly m: number) { super(m); } }",
    );
    assert_eq!(found, ["Q"]);
}

/// A subclass with a method of its own is found where a value of no static type
/// may be the ancestor's instance, and not where only typed code reads it.
#[test]
fn a_method_of_the_subclass_counts_where_an_erased_value_is_read() {
    let classes = "class P { constructor(readonly n: number) {} }\nclass Q extends P { twice(): number { return this.n * 2; } }\nfunction reads(p: P): number { return p.n; }\nfunction probes(p: any): boolean { return !!p.twice; }";
    let typed = format!("{classes}\nfunction f(): number {{ return reads(new Q(1)); }}");
    let probed = format!("{typed}\nfunction g(p: P): boolean {{ return probes(p); }}");
    assert_eq!(
        upcasts_in(&typed),
        Vec::<String>::new(),
        "only typed readers"
    );
    assert_eq!(upcasts_in(&probed), ["Q"], "an erased reader");
}
