//! What each kind of edit concerns, on a small runtime.

use super::*;

/// A runtime with one thing of each kind that an edit can reach code through.
const RUNTIME: &str = r#"
const LIMIT: usize = 4;
const WIDER: usize = LIMIT + 1;
const START: Held = Held::empty();
thread_local! {
    static FIRST: Cell<usize> = const { Cell::new(0) };
    static SECOND: Cell<usize> = const { Cell::new(0) };
}
type Alias = Held;
#[derive(Debug, Clone, Default)]
struct Held { size: usize }
struct Outer { held: Held }
enum Shape { Dot, Line(usize) }
trait Shown {
    const KIND: &'static str;
    fn shown(&self) -> String { String::new() }
}
impl Shown for Held { const KIND: &'static str = "held"; }
impl Shown for Shape { const KIND: &'static str = "shape"; fn shown(&self) -> String { "shape".to_owned() } }
impl<T: Shown> Shown for Vec<T> { const KIND: &'static str = T::KIND; }
impl Held {
    const fn empty() -> Self { Self { size: 0 } }
    fn grow(&mut self) { self.size += 1; }
    fn same(self) -> Self { self }
}
impl PartialEq for Held { fn eq(&self, other: &Self) -> bool { self.size == other.size } }
macro_rules! smelt_sized { ($name:ident) => { impl Sized2 for $name { fn sized(&self) -> usize { 0 } } }; }
smelt_sized!(Outer);
fn limited(size: usize) -> bool { size > LIMIT }
fn wide() -> usize { WIDER }
fn starts() -> usize { START.size }
fn counts() -> usize { FIRST.get() }
fn others() -> usize { SECOND.get() }
fn aliased(held: &Alias) -> usize { held.size }
fn outer() -> Outer { Outer { held: Default::default() } }
fn dots() -> Vec<Shape> { use Shape::*; vec![Dot] }
fn lines() -> Vec<Shape> { [1].map(Shape::Line).into() }
fn calls(outer: &Outer) -> usize { outer.held.grow_by(1) }
fn kind<T: Shown>() -> &'static str { T::KIND }
fn alone() -> usize { 1 }
fn printed() { if LAST.elapsed(Instant::now()) { flushed() } }
fn flushed() {}
#[inline(always)]
fn now() -> Instant { Instant::now() }
fn asked() -> bool { now().is_late() }
thread_local! { static ENVIRON: Names = env::vars().collect(); }
fn named() -> usize { ENVIRON.with(Names::len) }
"#;

/// What replacing `from` in the small runtime changes.
fn ran(from: &str, to: &str) -> Reach {
    edited(RUNTIME, from, to)
}

/// What replacing `from` in `runtime` changes.
fn edited(runtime: &str, from: &str, to: &str) -> Reach {
    assert_eq!(runtime.matches(from).count(), 1, "`{from}` is there once");
    let old = source(runtime);
    let changed = runtime.replacen(from, to, 1);
    let new = source(changed.as_str());
    between(&old, &new)
}

/// The source with one file of this text.
fn source(text: &str) -> Source {
    let source = parse([("file", text)]);
    assert!(source.is_ok(), "{source:?} of {text}");
    source.unwrap_or_default()
}

/// Checks that `reach` has the functions `with`, and none of `without`.
fn holds(functions: &BTreeSet<Function>, with: &[&str], without: &[&str]) {
    let has = |name: &str| functions.iter().any(|function| function.name == name);
    for name in with {
        assert!(has(name), "`{name}` is missing in {functions:?}");
    }
    for name in without {
        assert!(!has(name), "`{name}` is in {functions:?}");
    }
}

#[test]
fn an_unchanged_runtime_concerns_nobody() {
    let reach = ran(
        "fn alone() -> usize { 1 }",
        "// A comment.\nfn alone()   -> usize { 1 }",
    );
    assert!(reach.ran.is_empty() && reach.linked.is_empty() && reach.named.is_empty());
    assert!(reach.everything.is_empty() && reach.edited.is_empty());
}

#[test]
fn a_body_concerns_the_programs_that_ran_it() {
    let reach = ran("fn alone() -> usize { 1 }", "fn alone() -> usize { 2 }");
    assert_eq!(reach.ran.len(), 1);
    holds(&reach.ran, &["alone"], &[]);
    assert!(reach.linked.is_empty() && reach.named.is_empty());
}

#[test]
fn a_signature_concerns_the_programs_that_contain_it() {
    let reach = ran("fn alone() -> usize { 1 }", "fn alone() -> u8 { 1 }");
    holds(&reach.linked, &["alone"], &["kind"]);
}

#[test]
fn a_constant_is_followed_through_constants() {
    let reach = ran("LIMIT: usize = 4", "LIMIT: usize = 5");
    holds(&reach.ran, &["limited", "wide"], &["alone", "counts"]);
}

#[test]
fn a_constant_function_concerns_who_names_what_it_made() {
    let reach = ran("Self { size: 0 }", "Self { size: 1 }");
    holds(&reach.ran, &["empty", "starts"], &["alone"]);
}

#[test]
fn each_static_of_a_thread_is_followed_alone() {
    // Both are one item of text, so an edit of one concerns the readers of both.
    let reach = ran(
        "SECOND: Cell<usize> = const { Cell::new(0) }",
        "SECOND: Cell<usize> = const { Cell::new(1) }",
    );
    holds(&reach.ran, &["others"], &["alone"]);
}

#[test]
fn a_type_concerns_its_derived_code_and_all_that_names_it() {
    let reach = ran(
        "struct Held { size: usize }",
        "struct Held { size: usize, more: usize }",
    );
    // `outer` makes one without naming it, through the derived `default`.
    holds(
        &reach.ran,
        &[
            "fmt", "clone", "default", "same", "grow", "aliased", "starts",
        ],
        &["alone", "lines"],
    );
}

#[test]
fn a_type_is_named_by_its_variants() {
    let reach = ran("enum Shape { Dot,", "enum Shape { Dot, Curve,");
    holds(&reach.ran, &["dots", "lines", "shown"], &["alone"]);
}

#[test]
fn a_new_method_concerns_who_calls_one_of_its_name() {
    let reach = ran(
        "fn grow(&mut self)",
        "fn grow_by(&self, by: usize) -> usize { by }\n    fn grow(&mut self)",
    );
    holds(&reach.ran, &["calls"], &["alone", "same"]);
    assert!(reach.named.contains("grow_by"));
}

#[test]
fn a_method_that_goes_away_concerns_who_called_it() {
    let reach = ran("fn shown(&self) -> String { \"shape\".to_owned() }", "");
    holds(&reach.ran, &["shown"], &["alone"]);
    holds(&reach.linked, &["shown"], &["alone"]);
}

#[test]
fn an_operator_concerns_every_value_of_its_type() {
    let reach = ran(
        "impl PartialEq for Held {",
        "impl Drop for Held { fn drop(&mut self) {} }\nimpl PartialEq for Held {",
    );
    // Nothing names `Drop`; a value of `Held` is enough.
    holds(&reach.ran, &["same", "grow", "default"], &["alone"]);
}

#[test]
fn an_impl_for_no_one_type_concerns_everything() {
    let reach = ran(
        "impl<T: Shown> Shown for Vec<T>",
        "impl<T: Shown + Clone> Shown for Vec<T>",
    );
    assert!(!reach.everything.is_empty());
}

#[test]
fn a_constant_of_a_trait_is_read_through_a_parameter() {
    let reach = ran(
        "KIND: &'static str = \"held\"",
        "KIND: &'static str = \"hold\"",
    );
    holds(&reach.ran, &["kind"], &["alone"]);
}

#[test]
fn a_macro_concerns_the_functions_it_makes() {
    let reach = ran(
        "fn sized(&self) -> usize { 0 }",
        "fn sized(&self) -> usize { 1 }",
    );
    holds(&reach.ran, &["sized"], &["alone"]);
}

#[test]
fn a_macro_used_for_another_type_concerns_its_values() {
    let reach = ran(
        "smelt_sized!(Outer);",
        "smelt_sized!(Outer);\nsmelt_sized!(Shape);",
    );
    holds(&reach.ran, &["dots", "sized"], &["alone"]);
}

#[test]
fn a_condition_is_part_of_what_it_guards() {
    let runtime = "// @smelt:item one when small\nfn one() {}\n// @smelt:item-end\nfn two() {}\n";
    let reach = edited(runtime, "when small", "when large");
    holds(&reach.linked, &["one"], &["two"]);
}

#[test]
fn text_the_compiler_cannot_see_concerns_everything() {
    let runtime = "fn one() {}\n//= fn two() {}\n";
    assert!(
        !edited(runtime, "//= fn two() {}", "//= fn two() { one() }")
            .everything
            .is_empty()
    );
}

#[test]
fn a_function_varies_that_reads_the_moment_or_names_what_does() {
    let varying = ran("fn alone() -> usize { 1 }", "fn alone() -> usize { 2 }").varying;
    let names: Vec<&str> = varying.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["asked", "named", "now", "printed"]);
}

#[test]
fn a_program_can_read_the_moment_itself() {
    let reads = |own: &[&str]| may_read(&own.iter().copied().collect());
    assert!(reads(&["std", "env", "var", "main"]));
    assert!(!reads(&["env", "main"]));
}

#[test]
fn a_test_is_concerned_by_its_helpers_and_its_quotes() {
    let suite = |helper: &str| {
        format!(
            "fn helper() {{ {helper} }}\nfn by_helper() {{ helper() }}\nfn by_quote() {{ has(\"fn alone() -> usize\") }}\nfn neither() {{ has(\"nothing of it\") }}"
        )
    };
    let (before, after) = (suite("one()"), suite("two()"));
    let old = source(before.as_str());
    let new = source(after.as_str());
    let body = ran("fn alone() -> usize { 1 }", "fn alone() -> usize { 2 }");
    let concerned = tests(&old, &new, &body);
    assert!(concerned.contains("by_helper") && concerned.contains("by_quote"));
    assert!(!concerned.contains("neither"));
}

#[test]
fn who_uses_a_changed_signature_may_not_compile() {
    let signature = ran("fn alone() -> usize { 1 }", "fn alone() -> u32 { 1 }");
    let body = ran("fn alone() -> usize { 1 }", "fn alone() -> usize { 2 }");
    holds(&body.checked, &["alone"], &["kind"]);
    holds(&signature.checked, &["alone"], &["kind"]);
    let users: Vec<_> = source(RUNTIME).naming("alone").collect();
    assert!(!users.is_empty() && users.iter().all(|user| signature.checked.contains(user)));
}
