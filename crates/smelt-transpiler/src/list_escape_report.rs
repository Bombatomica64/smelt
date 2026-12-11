//! Markdown/JSON reporting for the MIR list escape analysis.
//!
//! Lowers a Smelt manifest all the way to optimized MIR — the same MIR codegen
//! consumes — runs [`smelt_mir::analyze_list_escapes`], and renders the
//! population counts. The point of the command is to price a hypothetical
//! "tiered" list representation (a plain `Vec<T>` for lists that provably need
//! neither a shared buffer nor interior mutability) *before* building it: the
//! report says how many list-typed locals would qualify and where they are.
//!
//! The command changes nothing about codegen. It exists so the decision is made
//! from a count rather than from inspection of a few hand-picked functions.
//!
//! Escape reasons are split into genuine escapes (returned, passed, captured,
//! stored, erased) and conservative ones (the analysis could not prove
//! confinement). That split matters when reading the numbers: only the
//! conservative half could ever move with a more precise analysis.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use smelt_mir::{BodyKey, BodyListEscape, EscapeReason, ListLocalClass};

use crate::{
    lowering,
    report::{ReportFormat, count_share, push_fmt},
};

/// Inputs for one report run.
pub(crate) struct ListEscapeReportOptions<'a> {
    /// Smelt manifest to lower.
    pub manifest: &'a Path,
    /// Command-line defines, over the manifest's.
    pub defines: &'a [(String, String)],
    /// Rendering format.
    pub format: ReportFormat,
    /// Function names to expand into a per-local detail section. Matching is on
    /// the MIR function name, which is the `snake_case`d source name.
    pub functions: &'a [String],
    /// How many rows the "top bodies by local lists" table keeps.
    pub top: usize,
}

/// Tallies for one corpus or one body group.
#[derive(Debug, Default, Clone, Copy)]
struct ClassCounts {
    /// Lists whose buffer can be observed outside the frame.
    escaping: usize,
    /// Lists confined to the frame but named by more than one live local.
    aliased: usize,
    /// Confined, single-named, never written through.
    local_immutable: usize,
    /// Confined, single-named, written through in place.
    local_mutated: usize,
    /// Single-named and frame-owned until a move of that name hands it out.
    handed_off: usize,
}

impl ClassCounts {
    /// Total list-typed locals counted.
    fn total(self) -> usize {
        [
            self.escaping,
            self.aliased,
            self.local_immutable,
            self.local_mutated,
            self.handed_off,
        ]
        .into_iter()
        .fold(0, usize::saturating_add)
    }

    /// Confined lists — the population a tiered representation could take.
    const fn confined(self) -> usize {
        self.local_immutable + self.local_mutated
    }

    /// Add one classified local.
    const fn add(&mut self, class: ListLocalClass) {
        let slot = match class {
            ListLocalClass::Escaping => &mut self.escaping,
            ListLocalClass::Aliased => &mut self.aliased,
            ListLocalClass::LocalImmutable => &mut self.local_immutable,
            ListLocalClass::LocalMutated => &mut self.local_mutated,
            ListLocalClass::HandedOff => &mut self.handed_off,
        };
        *slot = slot.saturating_add(1);
    }
}

/// Lower `manifest` to optimized MIR and render the list-escape report.
pub(crate) fn list_escape_report(
    options: &ListEscapeReportOptions<'_>,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut config = crate::config_parser::parse_path(options.manifest)?;
    config.extend_defines(options.defines.iter().cloned());
    let krate = lowering::ManifestLowering::for_manifest(&config, options.manifest)?
        .check()?
        .into_measured()
        .lower()?
        .krate;
    let mir = lowering::lower_to_optimized_mir(&krate)?;
    let bodies = smelt_mir::analyze_list_escapes(&mir);
    let lowered = LoweredCounts::of(&bodies, &smelt_codegen_rust::vec_list_locals(&mir)?);

    Ok(match options.format {
        ReportFormat::Markdown => {
            let mut out = render_markdown(config.project_name(), &bodies, &lowered, options);
            render_element_borrows(&mut out, &mir);
            out
        }
        ReportFormat::Json => render_json(config.project_name(), &bodies, &lowered)?,
    })
}

/// How many list locals, and buffers, the Rust backend emits as `Vec<T>`.
#[derive(Debug, Default, Clone, Copy)]
struct LoweredCounts {
    /// Locals, every body.
    locals: usize,
    /// Buffer groups, every body.
    buffers: usize,
    /// Locals outside `#[test]` bodies.
    non_test_locals: usize,
    /// Buffer groups outside `#[test]` bodies.
    non_test_buffers: usize,
}

impl LoweredCounts {
    /// Count the facts of `bodies` whose local the backend lowers (`lowered`).
    fn of(
        bodies: &[BodyListEscape],
        lowered: &std::collections::HashMap<
            smelt_mir::FuncId,
            std::collections::HashSet<smelt_mir::LocalId>,
        >,
    ) -> Self {
        let mut counts = Self::default();
        for body in bodies {
            let BodyKey::Function(id) = body.key else {
                continue;
            };
            let Some(locals) = lowered.get(&id) else {
                continue;
            };
            let lowered_facts = body
                .locals
                .iter()
                .filter(|fact| locals.contains(&fact.local));
            let count = lowered_facts.clone().count();
            let buffers = lowered_facts
                .map(|fact| fact.group.0)
                .collect::<BTreeSet<_>>()
                .len();
            counts.locals = counts.locals.saturating_add(count);
            counts.buffers = counts.buffers.saturating_add(buffers);
            if !body.is_test {
                counts.non_test_locals = counts.non_test_locals.saturating_add(count);
                counts.non_test_buffers = counts.non_test_buffers.saturating_add(buffers);
            }
        }
        counts
    }
}

/// Sum the class counts of every body matching `keep`.
fn tally(bodies: &[BodyListEscape], keep: impl Fn(BodyKey) -> bool) -> ClassCounts {
    tally_bodies(bodies, |body| keep(body.key))
}

/// Sum the class counts of every body matching a whole-body predicate.
fn tally_bodies(bodies: &[BodyListEscape], keep: impl Fn(&BodyListEscape) -> bool) -> ClassCounts {
    let mut counts = ClassCounts::default();
    for body in bodies.iter().filter(|body| keep(body)) {
        for fact in &body.locals {
            counts.add(fact.class);
        }
    }
    counts
}

/// Sum the class counts once per *buffer*, not once per local.
///
/// HIR lowering routes one source array through a chain of moved temporaries,
/// so counting locals over-counts allocation sites by the chain length. Every
/// local in a buffer group shares a class, so collapsing to one row per
/// `(body, group)` gives the number of `Rc<RefCell<Vec<T>>>` allocations the
/// program actually performs.
fn tally_buffers(bodies: &[BodyListEscape], keep: impl Fn(&BodyListEscape) -> bool) -> ClassCounts {
    let mut counts = ClassCounts::default();
    for body in bodies.iter().filter(|body| keep(body)) {
        let mut seen = BTreeSet::new();
        for fact in &body.locals {
            if seen.insert(fact.group.0) {
                counts.add(fact.class);
            }
        }
    }
    counts
}

/// Render the Markdown report.
fn render_markdown(
    project: &str,
    bodies: &[BodyListEscape],
    lowered: &LoweredCounts,
    options: &ListEscapeReportOptions<'_>,
) -> String {
    let mut out = String::new();
    let all = tally(bodies, |_| true);
    let functions = tally(bodies, |key| matches!(key, BodyKey::Function(_)));
    let closures = tally(bodies, |key| matches!(key, BodyKey::Closure(_)));
    let product = tally_bodies(bodies, |body| !body.is_test);
    let tests = tally_bodies(bodies, |body| body.is_test);
    let buffers = tally_buffers(bodies, |_| true);
    let product_buffers = tally_buffers(bodies, |body| !body.is_test);

    push_fmt(
        &mut out,
        format_args!("# List escape report — `{project}`\n\n"),
    );
    push_fmt(
        &mut out,
        format_args!(
            "Every list-typed MIR local in every function and closure body, classified by \
            whether a plain `Vec<T>` could replace its `Rc<RefCell<Vec<T>>>`. Unprovable \
            cases are counted as `escaping`; see the `smelt_mir::list_escape` module \
            docs for exactly which constructs that covers.\n\n"
        ),
    );

    push_fmt(&mut out, format_args!("## Population\n\n"));
    push_fmt(
        &mut out,
        format_args!("| class | all bodies | functions | closures |\n|---|---:|---:|---:|\n"),
    );
    for (label, pick) in [
        (
            "escaping",
            (all.escaping, functions.escaping, closures.escaping),
        ),
        (
            "aliased",
            (all.aliased, functions.aliased, closures.aliased),
        ),
        (
            "local-mutated",
            (
                all.local_mutated,
                functions.local_mutated,
                closures.local_mutated,
            ),
        ),
        (
            "local-immutable",
            (
                all.local_immutable,
                functions.local_immutable,
                closures.local_immutable,
            ),
        ),
        (
            "handed-off",
            (all.handed_off, functions.handed_off, closures.handed_off),
        ),
    ] {
        push_fmt(
            &mut out,
            format_args!(
                "| {label} | {} | {} | {} |\n",
                count_share(pick.0, all.total()),
                count_share(pick.1, functions.total()),
                count_share(pick.2, closures.total())
            ),
        );
    }
    push_fmt(
        &mut out,
        format_args!(
            "| **total** | {} | {} | {} |\n\n",
            all.total(),
            functions.total(),
            closures.total()
        ),
    );
    push_fmt(
        &mut out,
        format_args!(
            "Confined (`local-*`, the tierable population): **{}** of {} list locals.\n\n",
            count_share(all.confined(), all.total()),
            all.total()
        ),
    );

    push_fmt(
        &mut out,
        format_args!(
            "Lowered to a plain `Vec<T>` by the Rust backend (frame-owned, and every \
            definition and read spelled against a `Vec`): **{}** list locals in {} buffers \
            ({} locals in {} buffers outside tests).\n\n",
            lowered.locals, lowered.buffers, lowered.non_test_locals, lowered.non_test_buffers
        ),
    );

    // One buffer can be named by several MIR locals, because lowering moves a
    // value through a chain of temporaries. Allocations track buffers, so this
    // is the number that prices the optimization.
    push_fmt(&mut out, format_args!("### Per buffer, not per local\n\n"));
    push_fmt(
        &mut out,
        format_args!(
            "One `Rc<RefCell<Vec<T>>>` can be named by several MIR locals (lowering moves a \
            value through a chain of temporaries; every local in a group shares a class). \
            Collapsing each group to one row gives the allocation-site count.\n\n"
        ),
    );
    push_fmt(
        &mut out,
        format_args!("| class | all buffers | non-test buffers |\n|---|---:|---:|\n"),
    );
    for (label, everywhere, non_test) in [
        ("escaping", buffers.escaping, product_buffers.escaping),
        ("aliased", buffers.aliased, product_buffers.aliased),
        (
            "local-mutated",
            buffers.local_mutated,
            product_buffers.local_mutated,
        ),
        (
            "local-immutable",
            buffers.local_immutable,
            product_buffers.local_immutable,
        ),
        ("handed-off", buffers.handed_off, product_buffers.handed_off),
    ] {
        push_fmt(
            &mut out,
            format_args!(
                "| {label} | {} | {} |\n",
                count_share(everywhere, buffers.total()),
                count_share(non_test, product_buffers.total())
            ),
        );
    }
    push_fmt(
        &mut out,
        format_args!(
            "| **total** | {} | {} |\n\n",
            buffers.total(),
            product_buffers.total()
        ),
    );

    // Test bodies dominate a library corpus by line count, and a confined list
    // inside a `#[test]` is not code any runtime optimization would speed up.
    // Splitting them keeps the headline number honest. Closure bodies are not
    // attributable to a test, so they land in the non-test column.
    push_fmt(&mut out, format_args!("## Product code vs test code\n\n"));
    push_fmt(
        &mut out,
        format_args!("| class | non-test bodies | `#[test]` bodies |\n|---|---:|---:|\n"),
    );
    for (label, non_test, test) in [
        ("escaping", product.escaping, tests.escaping),
        ("aliased", product.aliased, tests.aliased),
        ("local-mutated", product.local_mutated, tests.local_mutated),
        (
            "local-immutable",
            product.local_immutable,
            tests.local_immutable,
        ),
        ("handed-off", product.handed_off, tests.handed_off),
    ] {
        push_fmt(
            &mut out,
            format_args!(
                "| {label} | {} | {} |\n",
                count_share(non_test, product.total()),
                count_share(test, tests.total())
            ),
        );
    }
    push_fmt(
        &mut out,
        format_args!(
            "| **total** | {} | {} |\n\n",
            product.total(),
            tests.total()
        ),
    );
    push_fmt(
        &mut out,
        format_args!(
            "Confined outside tests: **{}** of {} non-test list locals.\n\n",
            count_share(product.confined(), product.total()),
            product.total()
        ),
    );

    render_reasons_and_top_bodies(&mut out, bodies, &all, options);
    out
}

/// The sections on why lists escape, the top bodies, and any requested functions.
fn render_reasons_and_top_bodies(
    out: &mut String,
    bodies: &[BodyListEscape],
    all: &ClassCounts,
    options: &ListEscapeReportOptions<'_>,
) {
    push_fmt(out, format_args!("## Why the escaping lists escape\n\n"));
    push_fmt(
        out,
        format_args!("| reason | kind | count |\n|---|---|---:|\n"),
    );
    let mut reasons: BTreeMap<&'static str, (bool, usize)> = BTreeMap::new();
    for body in bodies {
        // A handed-off list carries the reason it is handed off for; only the
        // escaping ones are counted here.
        for reason in body
            .locals
            .iter()
            .filter(|fact| fact.class == ListLocalClass::Escaping)
            .filter_map(|fact| fact.reason)
        {
            let entry = reasons
                .entry(reason.label())
                .or_insert((reason.is_genuine(), 0));
            entry.1 += 1;
        }
    }
    let mut rows = reasons.into_iter().collect::<Vec<_>>();
    rows.sort_by(|left, right| right.1.1.cmp(&left.1.1).then(left.0.cmp(right.0)));
    let genuine: usize = rows
        .iter()
        .filter(|(_, (is_genuine, _))| *is_genuine)
        .map(|(_, (_, count))| *count)
        .sum();
    for (label, (is_genuine, count)) in &rows {
        let kind = if *is_genuine {
            "genuine"
        } else {
            "conservative"
        };
        push_fmt(out, format_args!("| {label} | {kind} | {count} |\n"));
    }
    push_fmt(
        out,
        format_args!(
            "\n{} of {} escapes are genuine; the remaining {} are conservative — a more \
            precise analysis could in principle recover some of them.\n\n",
            genuine,
            all.escaping,
            all.escaping.saturating_sub(genuine)
        ),
    );

    push_fmt(
        out,
        format_args!("## Top non-test bodies by confined list locals\n\n"),
    );
    push_fmt(
        out,
        format_args!(
            "| body | local-mutated | local-immutable | aliased | escaping |\n|---|---:|---:|---:|---:|\n"
        ),
    );
    let mut ranked = bodies
        .iter()
        .filter(|body| body.local_count() > 0)
        .collect::<Vec<_>>();
    ranked.retain(|body| !body.is_test);
    ranked.sort_by(|left, right| {
        right
            .local_count()
            .cmp(&left.local_count())
            .then_with(|| left.name.cmp(&right.name))
    });
    for body in ranked.iter().take(options.top) {
        push_fmt(
            out,
            format_args!(
                "| `{}` | {} | {} | {} | {} |\n",
                body.name,
                body.count(ListLocalClass::LocalMutated),
                body.count(ListLocalClass::LocalImmutable),
                body.count(ListLocalClass::Aliased),
                body.count(ListLocalClass::Escaping)
            ),
        );
    }
    if ranked.is_empty() {
        push_fmt(out, format_args!("| _(none)_ | 0 | 0 | 0 | 0 |\n"));
    }
    out.push('\n');

    if !options.functions.is_empty() {
        push_fmt(out, format_args!("## Requested functions\n\n"));
        for wanted in options.functions {
            let matches = bodies
                .iter()
                .filter(|body| body.name == *wanted)
                .collect::<Vec<_>>();
            push_fmt(out, format_args!("### `{wanted}`\n\n"));
            if matches.is_empty() {
                push_fmt(
                    out,
                    format_args!("_no body with that name, or it has no list locals._\n\n"),
                );
                continue;
            }
            for body in matches {
                push_fmt(
                    out,
                    format_args!("| local | name | class | reason | mutated |\n"),
                );
                push_fmt(out, format_args!("|---|---|---|---|---|\n"));
                for fact in &body.locals {
                    push_fmt(
                        out,
                        format_args!(
                            "| `%{}` | {} | {} | {} | {} |\n",
                            fact.local.0,
                            fact.name.as_deref().unwrap_or("_(temp)_"),
                            fact.class.label(),
                            fact.reason.map_or("—", EscapeReason::label),
                            if fact.mutated { "yes" } else { "no" }
                        ),
                    );
                }
                out.push('\n');
            }
        }
    }
}

/// Render the JSON form: totals plus one entry per body.
fn render_json(
    project: &str,
    bodies: &[BodyListEscape],
    lowered: &LoweredCounts,
) -> Result<String, Box<dyn std::error::Error>> {
    let all = tally(bodies, |_| true);
    let buffers = tally_buffers(bodies, |_| true);
    let body_entries = bodies
        .iter()
        .map(|body| {
            serde_json::json!({
                "body": body.name,
                "kind": match body.key {
                    BodyKey::Function(_) => "function",
                    BodyKey::Closure(_) => "closure",
                },
                "is_test": body.is_test,
                "locals": body
                    .locals
                    .iter()
                    .map(|fact| serde_json::json!({
                        "local": fact.local.0,
                        "group": fact.group.0,
                        "name": fact.name,
                        "class": fact.class.label(),
                        "reason": fact.reason.map(EscapeReason::label),
                        "mutated": fact.mutated,
                    }))
                    .collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();
    let document = serde_json::json!({
        "project": project,
        "totals": {
            "escaping": all.escaping,
            "aliased": all.aliased,
            "local_mutated": all.local_mutated,
            "local_immutable": all.local_immutable,
            "handed_off": all.handed_off,
            "total": all.total(),
        },
        "buffer_totals": {
            "escaping": buffers.escaping,
            "aliased": buffers.aliased,
            "local_mutated": buffers.local_mutated,
            "local_immutable": buffers.local_immutable,
            "handed_off": buffers.handed_off,
            "total": buffers.total(),
        },
        "lowered_to_vec": {
            "locals": lowered.locals,
            "buffers": lowered.buffers,
            "non_test_locals": lowered.non_test_locals,
            "non_test_buffers": lowered.non_test_buffers,
        },
        "bodies": body_entries,
    });
    Ok(format!("{}\n", serde_json::to_string_pretty(&document)?))
}

/// The section on element reads in statements that run source code: how many
/// may hold their list's borrow across that code, and why the rest release it
/// (see `smelt_mir::list_borrow`).
fn render_element_borrows(out: &mut String, mir: &smelt_mir::Mir) {
    use smelt_mir::list_borrow::{ListBorrowFacts, SiteVerdict};
    let facts = ListBorrowFacts::compute(mir);
    let body_name = |key: BodyKey| match key {
        BodyKey::Function(func) => usize::try_from(func.0)
            .ok()
            .and_then(|index| mir.functions.get(index))
            .and_then(|function| mir.symbols.get(function.name))
            .unwrap_or("<unknown>")
            .to_owned(),
        BodyKey::Closure(id) => format!("<closure #{}>", id.0),
    };
    let mut counts: BTreeMap<String, (usize, BTreeSet<(String, u32)>)> = BTreeMap::new();
    let mut hazards: BTreeMap<(String, String), BTreeSet<u32>> = BTreeMap::new();
    for site in facts.sites() {
        let label = match &site.verdict {
            SiteVerdict::Confined => "confined".to_owned(),
            SiteVerdict::Resolved => "resolved".to_owned(),
            SiteVerdict::CallerChecked { bindings: 0 } => {
                "caller-checked (no binding site)".to_owned()
            }
            SiteVerdict::CallerChecked { .. } => "caller-checked".to_owned(),
            SiteVerdict::Hazard(route) => {
                hazards
                    .entry((route.label().to_owned(), body_name(site.body)))
                    .or_default()
                    .insert(site.list.0);
                format!("hazard: {}", route.label())
            }
        };
        let entry = counts.entry(label).or_default();
        entry.0 = entry.0.saturating_add(1);
        entry.1.insert((format!("{:?}", site.body), site.list.0));
    }
    let total: usize = counts.values().map(|(sites, _)| *sites).sum();
    push_fmt(out, format_args!("## Element reads across code\n\n"));
    push_fmt(
        out,
        format_args!(
            "Every list element read in a statement that runs source code (a call, a \
            callback, a dispatched method, an `await`), by whether that code may write the \
            list (`smelt_mir::list_borrow`). A `hazard` read releases the list's borrow \
            before the code runs; every other read may hold it.\n\n"
        ),
    );
    push_fmt(
        out,
        format_args!("| verdict | reads | (body, list) pairs |\n|---|---:|---:|\n"),
    );
    for (label, (sites, lists)) in &counts {
        push_fmt(
            out,
            format_args!(
                "| {label} | {} | {} |\n",
                count_share(*sites, total),
                lists.len()
            ),
        );
    }
    push_fmt(out, format_args!("| **total** | {total} | |\n\n"));
    if !hazards.is_empty() {
        push_fmt(
            out,
            format_args!("### Hazard reads\n\n| route | body | list locals |\n|---|---|---|\n"),
        );
        for ((route, body), locals) in &hazards {
            let names: Vec<String> = locals.iter().map(|local| format!("_{local}")).collect();
            push_fmt(
                out,
                format_args!("| {route} | `{body}` | {} |\n", names.join(", ")),
            );
        }
        push_fmt(out, format_args!("\n"));
    }
    render_element_locals(out, mir, &facts);
}

/// The section on named locals bound to an element read (`const item =
/// xs[i]`): how many only look at the value while nothing may write the list
/// (a view of the slot, no copy), and why the others keep their copy (see
/// `smelt_mir::list_borrow::ElementLocalVerdict`).
fn render_element_locals(
    out: &mut String,
    mir: &smelt_mir::Mir,
    facts: &smelt_mir::list_borrow::ListBorrowFacts,
) {
    use smelt_mir::list_borrow::ElementLocalVerdict;
    // A record, class or type-parameter element: the copy a view replaces
    // may allocate. Scalars, strings and other handles copy for free.
    fn may_allocate(mir: &smelt_mir::Mir, ty: smelt_hir::TypeId) -> bool {
        match mir.types.get(ty) {
            Some(smelt_hir::Type::TypeParam { .. } | smelt_hir::Type::Class { .. }) => true,
            Some(smelt_hir::Type::Tuple(items) | smelt_hir::Type::Union(items)) => {
                items.iter().any(|item| may_allocate(mir, *item))
            }
            Some(smelt_hir::Type::Optional(inner, _)) => may_allocate(mir, *inner),
            _ => false,
        }
    }
    let allocating = |local: &smelt_mir::list_borrow::ElementLocal| {
        let decls = match local.body {
            BodyKey::Function(func) => usize::try_from(func.0)
                .ok()
                .and_then(|index| mir.functions.get(index))
                .map(|function| &function.locals),
            BodyKey::Closure(id) => usize::try_from(id.0)
                .ok()
                .and_then(|index| mir.closures.get(index))
                .map(|closure| &closure.locals),
        };
        decls
            .and_then(|locals| locals.get(usize::try_from(local.local.0).ok()?))
            .is_some_and(|decl| may_allocate(mir, decl.ty))
    };
    let mut counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for local in facts.element_locals() {
        let label = match local.verdict {
            ElementLocalVerdict::View => "view".to_owned(),
            ElementLocalVerdict::Released(hazard) => format!("released: {}", hazard.label()),
            ElementLocalVerdict::Owned(owned) => format!("owned: {}", owned.label()),
        };
        let entry = counts.entry(label).or_default();
        entry.0 = entry.0.saturating_add(1);
        if allocating(local) {
            entry.1 = entry.1.saturating_add(1);
        }
    }
    let total: usize = counts.values().map(|(locals, _)| *locals).sum();
    push_fmt(out, format_args!("## Element locals\n\n"));
    push_fmt(
        out,
        format_args!(
            "Every local bound to a list element read (`const item = xs[i]`), by whether \
            every use only looks at the value and nothing may write the list while the \
            local lives (`view`: codegen may bind a view of the slot instead of a copy), \
            why a view could not live that long (`released`), or which use needs an \
            owned value (`owned`). Only a record, class or type-parameter element \
            costs an allocation to copy; codegen keeps the copy of any other.\n\n"
        ),
    );
    push_fmt(
        out,
        format_args!(
            "| verdict | locals | record, class or type-parameter elements |\n|---|---:|---:|\n"
        ),
    );
    for (label, (locals, allocating_locals)) in &counts {
        push_fmt(
            out,
            format_args!(
                "| {label} | {} | {allocating_locals} |\n",
                count_share(*locals, total)
            ),
        );
    }
    push_fmt(out, format_args!("| **total** | {total} | |\n\n"));
}
