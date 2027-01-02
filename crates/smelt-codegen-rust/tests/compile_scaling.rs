//! Compile-time scaling: the source → HIR → MIR → Rust pipeline must grow
//! roughly linearly with program size for the shapes real code repeats.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631) and its
//! `analysis-scaling` tests: `bun check` found cubic blowups in long
//! interface/class chains, long unions and intersections, big arrays built
//! line by line, and deep generics (oven-sh/bun#44895, #44890, #44748). Each
//! of those is a shape a compiler handles fine at the size of a unit test and
//! falls over on at the size of a real file, so a unit test cannot catch it;
//! only measuring how time GROWS can.
//!
//! # What is measured
//!
//! For each shape a generator writes a synthetic program at size `n` and at
//! `4n`. The whole in-process pipeline — `to_hir`, `lower_hir`, `optimize`
//! and `emit_source` — runs on each, nothing is compiled by `rustc`, and the
//! time is the minimum of [`RUNS`] runs (the minimum is the least noisy
//! estimate of the work itself). Time is the measuring thread's CPU time
//! where the platform reports it (see [`cpu_now`]), so a loaded machine that
//! deschedules the test does not count as work; the pipeline is
//! single-threaded, so that thread's time is all of it. A program at size 1 of the same shape is
//! measured too, and its time — the fixed cost of the prelude and the
//! pipeline's setup — is subtracted, so a superlinear term cannot hide behind
//! a large constant.
//!
//! # The assertion is a ratio, never a duration
//!
//! `t(4n) / t(n)` is 4 for linear work, 16 for quadratic and 64 for cubic. The
//! bound is [`MAX_GROWTH`] = `4 × 2.5` = 10: linear growth with headroom for
//! allocator and cache effects, well below quadratic. `n` is first doubled
//! until `t(n)` clears [`MIN_MEASURED`], so the ratio is never computed from
//! timer noise. No absolute time is asserted, so a slow machine or a debug
//! build cannot fail it — only a change in the ORDER of growth can.
//!
//! # Shapes whose OUTPUT is superlinear
//!
//! Some shapes need an emitted program that grows faster than the source: an
//! `extends` chain flattens every ancestor's members into each descendant, so
//! its output is O(n^2) by design. For those the bound is on the work per
//! byte of output instead (see [`assert_linear_in_output`]): time may grow
//! as fast as the output does, times the same 2.5 headroom, and no faster.
//! What that catches is a lookup that rescans per emitted item, the O(n)
//! factor on top of the output that made these shapes cubic before (#571).

#![expect(
    clippy::format_push_string,
    clippy::format_collect,
    reason = "the generators build small synthetic programs; one `format!` per \
              line reads like the program it writes, and their cost is not what is measured"
)]
#![expect(
    clippy::arithmetic_side_effects,
    reason = "sizes, indices and doubling over bounded test sizes (`MAX_N`)"
)]
#![expect(
    clippy::panic,
    clippy::expect_used,
    reason = "a pipeline rejection of a generated shape is a test failure, reported with the phase"
)]
#![expect(
    clippy::use_debug,
    clippy::print_stderr,
    reason = "the measured growth and phase times are reported on stderr for every shape"
)]

use std::{
    path::Path,
    rc::Rc,
    sync::Mutex,
    time::{Duration, Instant},
};

use smelt_frontend_ts::{HirCtx, predeclare_type_declarations_with_path, to_hir_with_path};
use smelt_hir::FileId;

/// Runs per size; the minimum is kept.
const RUNS: usize = 3;
/// The size ratio between the two measured programs.
const SCALE: usize = 4;
/// The largest accepted `t(SCALE·n) / t(n)`: linear (4) times 2.5.
const MAX_GROWTH: f64 = 10.0;
/// The smallest net time `t(n)` may have before the ratio is trusted.
const MIN_MEASURED: Duration = Duration::from_millis(50);
/// Upper bound on the calibrated `n`, so a pathological shape still finishes.
const MAX_N: usize = 1 << 14;

/// Calibration ceiling for shapes whose size is a nesting depth; see
/// [`assert_linear_up_to`].
const MAX_NESTING: usize = 128;

/// The largest accepted `time growth / output growth` for a shape whose
/// output is itself superlinear ([`assert_linear_in_output`]): the same 2.5
/// headroom [`MAX_GROWTH`] gives linear growth over its ideal 4.
const MAX_GROWTH_PER_OUTPUT: f64 = 2.5;

/// Serializes the shapes: timings taken while another shape runs on the next
/// core measure contention, not growth.
static SERIAL: Mutex<()> = Mutex::new(());

/// The time the work so far has taken, for differences between two reads.
///
/// The measuring thread's CPU time on Linux (`/proc/thread-self/schedstat`,
/// whose first field is the nanoseconds the thread ran), so time the thread
/// spent descheduled on a loaded machine is not counted; elsewhere the wall
/// clock since the first read.
fn cpu_now() -> Duration {
    static WALL_ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|stat| stat.split_whitespace().next()?.parse::<u64>().ok())
        .map_or_else(
            || WALL_ORIGIN.get_or_init(Instant::now).elapsed(),
            Duration::from_nanos,
        )
}

/// Time of each pipeline phase for one program ([`cpu_now`]).
#[derive(Clone, Copy, Default, Debug)]
struct Phases {
    /// `to_hir`.
    frontend: Duration,
    /// `lower_hir` + `optimize`.
    mir: Duration,
    /// `emit_source`.
    codegen: Duration,
    /// Bytes of emitted Rust, so a report can tell growth in the WORK apart
    /// from growth in the OUTPUT the program inherently needs.
    emitted_bytes: usize,
}

impl Phases {
    /// The whole pipeline.
    fn total(self) -> Duration {
        self.frontend + self.mir + self.codegen
    }
}

/// Makes ready to lower the source of a module to HIR; what it returns lowers it, once for
/// each run, and only that is timed.
///
/// Panics with the failing phase when the program does not lower: every
/// generated shape is a valid program that the pipeline accepts, and a
/// rejection is a regression this test should report, not time.
type Lower = fn(&str) -> Box<dyn Fn() -> smelt_hir::Crate + '_>;

/// [`Lower`] of a TypeScript module.
fn lower_typescript(source: &str) -> Box<dyn Fn() -> smelt_hir::Crate + '_> {
    Box::new(move || {
        // The manifest build's two frontend passes: type declarations are
        // predeclared across the crate first, then the module is lowered.
        let mut ctx = HirCtx::new();
        if let Err(error) =
            predeclare_type_declarations_with_path(source, FileId(0), "main.ts", &mut ctx)
        {
            panic!("type predeclaration failed: {error:?}\n{source}");
        }
        if let Err(error) = to_hir_with_path(source, FileId(0), "main.ts", &mut ctx) {
            panic!("HIR lowering failed: {error:?}\n{source}");
        }
        ctx.krate
    })
}

/// [`Lower`] of a Python module.
///
/// The type checker `ty` runs before the timed part, as it does in a build. It is a library
/// whose time grows faster than linear in the members of a union: counted here, it made
/// most of the time and hid what the compiler's own part does.
fn lower_python(source: &str) -> Box<dyn Fn() -> smelt_hir::Crate + '_> {
    let module = (String::new(), source.to_owned());
    let program = smelt_frontend_py::ProgramClasses::read(vec![module], Path::new("."));
    let program_classes = Rc::new(program);
    Box::new(move || {
        let mut ctx = smelt_frontend_py::HirCtx::new();
        ctx.program_classes = Rc::clone(&program_classes);
        if let Err(error) = smelt_frontend_py::to_hir(source, FileId(0), &mut ctx) {
            panic!("HIR lowering failed: {error:?}\n{source}");
        }
        ctx.krate
    })
}

/// Runs the in-process pipeline once over the source that `lower_ready` lowers and times
/// each phase.
fn run_pipeline(lower_ready: &dyn Fn() -> smelt_hir::Crate) -> Phases {
    let frontend_started = cpu_now();
    let krate = lower_ready();
    let frontend = cpu_now().saturating_sub(frontend_started);
    let mir_started = cpu_now();
    let mut mir = match smelt_mir::lower_hir(&krate) {
        Ok(mir) => mir,
        Err(errors) => panic!("MIR lowering failed: {errors:?}"),
    };
    smelt_mir::opt::optimize(&mut mir);
    let mir_time = cpu_now().saturating_sub(mir_started);
    let codegen_started = cpu_now();
    let emitted_bytes = match smelt_codegen_rust::emit_source(&mir) {
        Ok(emitted) => emitted.len(),
        Err(error) => panic!("Rust emission failed: {error}"),
    };
    let codegen = cpu_now().saturating_sub(codegen_started);
    Phases {
        frontend,
        mir: mir_time,
        codegen,
        emitted_bytes,
    }
}

/// The fastest time of each phase over [`RUNS`] runs, so that noise in one phase does not
/// choose the run whose other times are taken.
fn measure(lower: Lower, source: &str) -> Phases {
    let lower_ready = lower(source);
    (0..RUNS)
        .map(|_| run_pipeline(&*lower_ready))
        .reduce(|best, run| Phases {
            frontend: best.frontend.min(run.frontend),
            mir: best.mir.min(run.mir),
            codegen: best.codegen.min(run.codegen),
            emitted_bytes: run.emitted_bytes,
        })
        .unwrap_or_default()
}

/// Net time above the size-1 baseline, floored at a microsecond so a ratio is
/// always defined.
fn net(time: Duration, baseline: Duration) -> Duration {
    time.saturating_sub(baseline).max(Duration::from_micros(1))
}

/// How a shape grew from `n` to `SCALE·n`.
#[derive(Clone, Copy, Debug)]
struct Growth {
    /// `t(SCALE·n) / t(n)`, net of the size-1 baseline.
    time: f64,
    /// The same ratio of the time of `emit_source` alone.
    codegen: f64,
    /// The same ratio of emitted bytes, net of the size-1 program's.
    output: f64,
}

/// Calibrate `n`, measure `n` and `SCALE·n`, report, and return the growth.
///
/// Runs on a thread with a large stack: deeply nested shapes recurse in the
/// parser and the lowering, and the default test-thread stack is sized for
/// ordinary programs, not for the 4× size of a calibrated one.
fn growth(
    shape: &str,
    start: usize,
    max_n: usize,
    lower: Lower,
    generate: fn(usize) -> String,
) -> Growth {
    let _guard = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let shape_name = shape.to_owned();
    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || measure_growth(&shape_name, start, max_n, lower, generate))
        .expect("spawn the measuring thread");
    worker
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
}

/// The body of [`growth`], on the large-stack thread.
fn measure_growth(
    shape: &str,
    start: usize,
    max_n: usize,
    lower: Lower,
    generate: fn(usize) -> String,
) -> Growth {
    let baseline_phases = measure(lower, &generate(1));
    let baseline = baseline_phases.total();
    let baseline_bytes = baseline_phases.emitted_bytes;
    let mut n = start;
    let mut small = measure(lower, &generate(n));
    while net(small.total(), baseline) < MIN_MEASURED && n < max_n {
        n *= 2;
        small = measure(lower, &generate(n));
    }
    let large = measure(lower, &generate(n * SCALE));
    let ratio_of = |time: fn(Phases) -> Duration| {
        let above = |phases| net(time(phases), time(baseline_phases)).as_secs_f64();
        above(large) / above(small)
    };
    let ratio = ratio_of(Phases::total);
    let codegen = ratio_of(|phases| phases.codegen);
    let bytes = |phases: Phases| {
        f64::from(
            u32::try_from(phases.emitted_bytes.saturating_sub(baseline_bytes)).unwrap_or(u32::MAX),
        )
    };
    let output_growth = bytes(large) / bytes(small).max(1.0);
    eprintln!(
        "{shape}: n={n} baseline={baseline:?} t(n)={:?} t({SCALE}n)={:?} growth={ratio:.2} \
         codegen-growth={codegen:.2} output-growth={output_growth:.2} \
         [frontend {:?} -> {:?}, mir {:?} -> {:?}, codegen {:?} -> {:?}]",
        small.total(),
        large.total(),
        small.frontend,
        large.frontend,
        small.mir,
        large.mir,
        small.codegen,
        large.codegen,
    );
    Growth {
        time: ratio,
        codegen,
        output: output_growth,
    }
}

/// Assert the measured growth of `shape` is within [`MAX_GROWTH`].
fn assert_linear(shape: &str, start: usize, generate: fn(usize) -> String) {
    assert_linear_up_to(shape, start, MAX_N, generate);
}

/// [`assert_linear`] for a shape whose size is a NESTING depth, calibrated no
/// further than `max_n`.
///
/// A nested shape recurses once per level through the parser, the lowering
/// and the emitter, and under coverage instrumentation each debug frame is
/// large enough that a calibrated depth of a few hundred (×[`SCALE`] for the
/// large run) can exhaust even the measuring thread's stack. Where calibration
/// lands depends on the machine's speed, so without a cap the test overflowed
/// on some CI runs and not others. The cap keeps the depth deterministic; the
/// shape still measures growth, from a smaller absolute time.
fn assert_linear_up_to(shape: &str, start: usize, max_n: usize, generate: fn(usize) -> String) {
    let growth = growth(shape, start, max_n, lower_typescript, generate);
    assert_growth_is_linear(shape, growth.time);
}

/// Assert that `ratio`, the growth of `shape`, is within [`MAX_GROWTH`].
fn assert_growth_is_linear(shape: &str, ratio: f64) {
    assert!(
        ratio < MAX_GROWTH,
        "{shape}: t({SCALE}n)/t(n) = {ratio:.2}, above the linear bound {MAX_GROWTH} \
         (quadratic is {}, cubic {})",
        SCALE * SCALE,
        SCALE * SCALE * SCALE,
    );
}

/// Assert the time growth of `shape` is within [`MAX_GROWTH_PER_OUTPUT`]
/// times its output growth, calibrating no further than `max_n`.
///
/// For a shape whose emitted program is itself superlinear in the source (an
/// `extends` chain flattens every ancestor into each descendant, so it emits
/// O(n^2) members), [`assert_linear`]'s bound would fail on the output alone,
/// work a hand-written port has to do too. What must stay linear is the work
/// per emitted byte: time growing as fast as the output is the inherent cost,
/// and a further factor of `SCALE` on top of it (a per-member rescan of the
/// whole chain) is the regression this catches.
fn assert_linear_in_output(shape: &str, start: usize, max_n: usize, generate: fn(usize) -> String) {
    let growth = growth(shape, start, max_n, lower_typescript, generate);
    assert_growth_follows_output(shape, growth.time, growth.output);
}

/// Assert that `ratio`, a growth of `shape`, is within [`MAX_GROWTH_PER_OUTPUT`] times
/// `output`, the growth of its output.
fn assert_growth_follows_output(shape: &str, ratio: f64, output: f64) {
    let bound = MAX_GROWTH_PER_OUTPUT * output.max(1.0);
    assert!(
        ratio < bound,
        "{shape}: t({SCALE}n)/t(n) = {ratio:.2}, above {MAX_GROWTH_PER_OUTPUT} x the output growth \
         {output:.2} = {bound:.2}: the work per emitted byte grew with the program",
    );
}

/// `interface I1 extends I0 { .. }` … and a read through the last one.
fn interface_extends_chain(n: usize) -> String {
    let mut source = String::from("interface I0 { f0: number }\n");
    for k in 1..n {
        source.push_str(&format!(
            "interface I{k} extends I{} {{ f{k}: number }}\n",
            k - 1
        ));
    }
    let last = n - 1;
    source.push_str(&format!(
        "export function read(v: I{last}): number {{ return v.f0 + v.f{last}; }}\n"
    ));
    source
}

/// `class C1 extends C0 { .. }` …, each with a field and a method calling the
/// inherited one.
fn class_extends_chain(n: usize) -> String {
    let mut source =
        String::from("class C0 { a0: number = 0; m0(): number { return this.a0; } }\n");
    for k in 1..n {
        source.push_str(&format!(
            "class C{k} extends C{p} {{ a{k}: number = {k}; m{k}(): number {{ return this.a{k} + this.m{p}(); }} }}\n",
            p = k - 1
        ));
    }
    let last = n - 1;
    source.push_str(&format!("console.log(new C{last}().m{last}());\n"));
    source
}

/// `type U = "a0" | "a1" | …` and a function over it.
fn string_literal_union(n: usize) -> String {
    let members = (0..n)
        .map(|k| format!("\"a{k}\""))
        .collect::<Vec<_>>()
        .join(" | ");
    format!(
        "type U = {members};\nfunction name(u: U): string {{ return u; }}\nconsole.log(name(\"a0\"));\n"
    )
}

/// A discriminated union of `n` declared object shapes and a `switch` over it.
///
/// The members are declared interfaces. The same union written with INLINE
/// object-literal members (`{ kind: "k0"; v0: number } | ...`) does not lower
/// today -- emission fails with "cannot type the read of `kind` on
/// `SmeltUnknown`" at every size -- which is a lowering gap, not a scaling
/// question, so it is not what this shape measures.
fn discriminated_object_union(n: usize) -> String {
    let mut source = String::new();
    for k in 0..n {
        source.push_str(&format!(
            "interface K{k} {{ kind: \"k{k}\"; v{k}: number }}\n"
        ));
    }
    let members = (0..n)
        .map(|k| format!("K{k}"))
        .collect::<Vec<_>>()
        .join(" | ");
    let cases = (0..n)
        .map(|k| format!("    case \"k{k}\": return s.v{k};\n"))
        .collect::<String>();
    source.push_str(&format!(
        "type S = {members};\nfunction value(s: S): number {{\n  switch (s.kind) {{\n{cases}  }}\n  return -1;\n}}\nconst first: K0 = {{ kind: \"k0\", v0: 7 }};\nconsole.log(value(first));\n"
    ));
    source
}

/// A Python union of `n` dataclasses, with a function for each that compares a value
/// of the union with one of its class and puts it into a set of such values.
///
/// At least two, because `S = K0` is a plain name of a class, and a `set[S]` of one
/// does not lower today: a gap of its own, not this shape's question.
fn dataclass_union(size: usize) -> String {
    let n = size.max(2);
    let classes: String = (0..n)
        .map(|k| format!("@dataclass(frozen=True)\nclass K{k}:\n    v{k}: int\n\n"))
        .collect();
    let members = (0..n)
        .map(|k| format!("K{k}"))
        .collect::<Vec<_>>()
        .join(" | ");
    let uses: String = (0..n)
        .map(|k| {
            format!(
                "def use{k}(s: S, seen: set[S]) -> bool:\n    seen.add(K{k}({k}))\n    \
                 return s == K{k}({k})\n\n"
            )
        })
        .collect();
    format!(
        "from dataclasses import dataclass\n\n{classes}S = {members}\n\n{uses}\
         keys: set[S] = set()\nprint(use0(K0(0), keys), len(keys))\n"
    )
}

/// The TypeScript union of `n` interfaces that [`dataclass_union`] is in Python: a function
/// for each puts one into a list of such values and reads the property that tells them
/// apart.
fn used_object_union(n: usize) -> String {
    let interfaces: String = (0..n)
        .map(|k| format!("interface K{k} {{ kind: \"k{k}\"; v{k}: number }}\n"))
        .collect();
    let members = (0..n)
        .map(|k| format!("K{k}"))
        .collect::<Vec<_>>()
        .join(" | ");
    let uses: String = (0..n)
        .map(|k| {
            format!(
                "function use{k}(s: S, seen: S[]): boolean {{\n  \
                 seen.push({{ kind: \"k{k}\", v{k}: {k} }});\n  return s.kind === \"k{k}\";\n}}\n"
            )
        })
        .collect();
    format!(
        "{interfaces}type S = {members};\n{uses}const keys: S[] = [];\n\
         console.log(use0({{ kind: \"k0\", v0: 0 }}, keys), keys.length);\n"
    )
}

/// `type X = A0 & A1 & …` over `n` single-field interfaces (at least two).
///
/// At least two, because the one-member form is a plain alias of an
/// interface, `type X = A0`, and a parameter typed by such an alias does not
/// lower today ("cannot type the read of `f0` on `SmeltUnknown`") -- a
/// lowering gap of its own, not this shape's question.
fn long_intersection(size: usize) -> String {
    let n = size.max(2);
    let mut source = String::new();
    for k in 0..n {
        source.push_str(&format!("interface A{k} {{ f{k}: number }}\n"));
    }
    let members = (0..n)
        .map(|k| format!("A{k}"))
        .collect::<Vec<_>>()
        .join(" & ");
    let fields = (0..n)
        .map(|k| format!("f{k}: {k}"))
        .collect::<Vec<_>>()
        .join(", ");
    source.push_str(&format!(
        "type X = {members};\nfunction first(x: X): number {{ return x.f0; }}\nconst value: X = {{ {fields} }};\nconsole.log(first(value));\n"
    ));
    source
}

/// One array literal with an element per line.
fn array_literal_lines(n: usize) -> String {
    let elements = (0..n).map(|k| format!("  {k},\n")).collect::<String>();
    format!("const values: number[] = [\n{elements}];\nconsole.log(values.length);\n")
}

/// One dictionary literal with a text per line, in a function.
fn constant_dictionary(n: usize) -> String {
    let entries = (0..n)
        .map(|k| format!("    k{k}: \"v{k}\",\n"))
        .collect::<String>();
    format!(
        "function table(): Record<string, string> {{\n  return {{\n{entries}  }};\n}}\nconsole.log(Object.keys(table()).length);\n"
    )
}

/// A function that throws for a negative argument, called by the `try` shapes.
const CHECKED: &str = "function checked(k: number): number {\n  if (k < 0) throw new Error(\"negative \" + k);\n  return k;\n}\n";

/// One function with `n` `try` regions in sequence, each reached by two
/// throwing calls, so each is a labelled region with one `catch` block.
fn many_try_regions(n: usize) -> String {
    let regions = (0..n)
        .map(|k| {
            format!(
                "  try {{ total += checked({k}); total += checked({k} + 1); }} catch (e) {{ total -= 1; }}\n"
            )
        })
        .collect::<String>();
    format!(
        "{CHECKED}function run(): number {{\n  let total = 0;\n{regions}  return total;\n}}\nconsole.log(run());\n"
    )
}

/// One `try` whose body is `n` throwing calls, all reaching one `catch`.
fn try_with_many_calls(n: usize) -> String {
    let calls = (0..n)
        .map(|k| format!("    total += checked({k});\n"))
        .collect::<String>();
    format!(
        "{CHECKED}function run(): number {{\n  let total = 0;\n  try {{\n{calls}  }} catch (e) {{\n    total = -1;\n  }}\n  return total;\n}}\nconsole.log(run());\n"
    )
}

/// An empty array filled by `n` `push` statements.
fn array_push_statements(n: usize) -> String {
    let pushes = (0..n)
        .map(|k| format!("values.push({k});\n"))
        .collect::<String>();
    format!("const values: number[] = [];\n{pushes}console.log(values.length);\n")
}

/// `Box<Box<…<number>>>` nested `n` deep, read back through `n` `.value`s.
fn nested_generic_type(n: usize) -> String {
    let ty = (0..n).fold("number".to_owned(), |inner, _| format!("Box<{inner}>"));
    let read = (0..n).fold("b".to_owned(), |inner, _| format!("{inner}.value"));
    format!(
        "interface Box<T> {{ value: T }}\nexport function unwrap(b: {ty}): number {{ return {read}; }}\n"
    )
}

/// `id(id(…id(1)…))`, `n` generic calls deep.
fn generic_call_chain(n: usize) -> String {
    let call = (0..n).fold("1".to_owned(), |inner, _| format!("id({inner})"));
    format!("function id<T>(x: T): T {{ return x; }}\nconst v = {call};\nconsole.log(v);\n")
}

/// One function that lends a list of its own to each of `n` calls.
fn calls_with_lent_lists(n: usize) -> String {
    let calls: String = (0..n)
        .map(|i| {
            format!("const items{i}: Item[] = [{{ name: \"n{i}\" }}];\nout += first(items{i});\n")
        })
        .collect();
    format!(
        "type Item = {{ name: string }};\n\
         function first(items: Item[]): string {{\n  return items[0]!.name;\n}}\n\
         let out = \"\";\n{calls}console.log(out);\n"
    )
}

/// One function that reads `n` elements of a list into names, with a write of the
/// list after the last use of each.
fn elements_before_writes(n: usize) -> String {
    let reads: String = (0..n)
        .map(|i| {
            format!(
                "  const item{i} = items[{i}]!;\n  out += item{i}.name;\n  \
                 items.push({{ name: \"n{i}\", tags: [] }});\n"
            )
        })
        .collect();
    format!(
        "interface Item {{ name: string; tags: string[] }}\n\
         function all(items: Item[]): string {{\n  let out = \"\";\n{reads}  return out;\n}}\n\
         const items: Item[] = [];\n\
         for (let i = 0; i < {n}; i += 1) items.push({{ name: \"a\", tags: [] }});\n\
         console.log(all(items));\n"
    )
}

/// One function body of `n` dependent statements.
fn long_function(n: usize) -> String {
    let mut body = String::from("  let a0 = 0;\n");
    for k in 1..n {
        body.push_str(&format!("  let a{k} = a{} + {k};\n", k - 1));
    }
    format!(
        "function big(): number {{\n{body}  return a{};\n}}\nconsole.log(big());\n",
        n - 1
    )
}

/// `n` small functions, each calling the previous one.
fn function_call_ladder(n: usize) -> String {
    let mut source = String::from("function f0(x: number): number { return x + 1; }\n");
    for k in 1..n {
        source.push_str(&format!(
            "function f{k}(x: number): number {{ return f{}(x) + 1; }}\n",
            k - 1
        ));
    }
    source.push_str(&format!("console.log(f{}(0));\n", n - 1));
    source
}

/// Quadratic OUTPUT, linear work per emitted byte: interface `I{k}` flattens
/// to a struct of `k` fields, so the emitted program holds sum(k) = O(n^2)
/// fields -- the layout a hand-written port of an `extends` chain also has.
/// The bound is therefore on time growth against output growth (#571):
/// 15.5-18.9 at n=128 against output growth 15.9. The cubic term this
/// catches was `lower_effective_interface_fields` re-flattening every
/// ancestor for every interface; with that memo disabled the growth is 47 at
/// n=128, over the bound of 39.8.
#[test]
fn interface_extends_chain_scales_linearly() {
    assert_linear_in_output(
        "interface extends chain",
        16,
        MAX_N,
        interface_extends_chain,
    );
}

/// Quadratic OUTPUT, linear work per emitted byte: inheritance is
/// FLATTENED, every subclass re-emits every inherited field and method
/// (`effective_class_methods`), so the output itself is O(n^2) and the bound
/// is on time growth against output growth (#571): 10-15 at n=32 against
/// output growth 16.1. The further O(n) factor this catches (growth 49 at
/// n=32, over the bound of 40.3) was each field access re-deriving the
/// class's flattened layout (`effective_class_fields`), each class's impl
/// rescanning every body for `super` calls, and every function body
/// re-holding every crate name; emission reads layouts from a per-class
/// cache (`EmitContext::class_layout`), scans `super` calls once
/// (`EmitContext::super_calls`) and builds body scopes over one shared set.
/// Smaller n hides the factor behind the fixed per-class cost.
#[test]
fn class_extends_chain_scales_linearly() {
    assert_linear_in_output("class extends chain", 32, MAX_N, class_extends_chain);
}

#[test]
fn string_literal_union_scales_linearly() {
    assert_linear("string-literal union", 32, string_literal_union);
}

/// Every `s.v{k}` read asks each of the n members for its field type, so a
/// per-ask walk of all HIR items made this quadratic in the frontend (growth
/// 13.4 at n=128): `ModuleBuilder::find_interface` resolves a name through
/// an index of the crate's type declarations now (`type_declarations`), and
/// a `switch` judges each member's discriminant once rather than per case
/// (growth 6 at n=128, #571). Below n=128 the walk hides behind fixed cost.
#[test]
fn discriminated_object_union_scales_linearly() {
    assert_linear(
        "discriminated object union",
        128,
        discriminated_object_union,
    );
}

/// Whether a union compares and hashes by the types of its arms is asked at every
/// use of it, and the answer looks at every arm.
///
/// The time of codegen is held to the bound by itself too: the frontend's hid that it grew
/// 13 times.
#[test]
fn dataclass_union_scales_linearly() {
    let shape = "union of dataclasses";
    let growth = growth(shape, 64, MAX_N, lower_python, dataclass_union);
    assert_growth_is_linear(shape, growth.time);
    assert_growth_is_linear("codegen of the union of dataclasses", growth.codegen);
}

/// A read of a property of a union has the type that all its arms give it, and each function
/// asks for that several times: an answer found anew each time, with a walk of all
/// interfaces for each arm, made this cubic.
///
/// Each function has an arm for each member, so the text is not linear either and the time
/// is held to its growth. Only the time of codegen: the frontend's own for this shape is not
/// linear yet.
#[test]
fn used_object_union_codegen_scales_with_its_output() {
    let shape = "object union with a use for each arm";
    let growth = growth(shape, 32, MAX_N, lower_typescript, used_object_union);
    assert_growth_follows_output(shape, growth.codegen, growth.output);
}

/// The object literal's contextual type resolves every member interface by
/// name (`object_literal_type`, `contextual_record_literal_type`,
/// `class_field_type`); a walk of all HIR items per lookup made this
/// quadratic (growth 11 at n=1024; 5.4-5.6 with the index). Same index as
/// the discriminated union (#571).
#[test]
fn long_intersection_scales_linearly() {
    assert_linear("long intersection", 1024, long_intersection);
}

#[test]
fn array_literal_lines_scale_linearly() {
    assert_linear(
        "array literal, one element per line",
        64,
        array_literal_lines,
    );
}

/// Each `try` is a labelled region the emitter finds the end of, and the
/// definite-assignment and range analyses run over every block: a per-region
/// walk of the whole function made this quadratic.
#[test]
fn many_try_regions_scale_linearly() {
    assert_linear("try regions in one function", 16, many_try_regions);
}

/// Every call of the `try` body is an edge into the one `catch` block, and a
/// candidate end of the region: a per-call scan of the others made this
/// quadratic.
#[test]
fn try_with_many_calls_scale_linearly() {
    assert_linear("throwing calls in one try body", 32, try_with_many_calls);
}

#[test]
fn array_push_statements_scale_linearly() {
    assert_linear("array filled by push statements", 64, array_push_statements);
}

/// Quadratic OUTPUT, linear work per emitted byte: each of the n `.value`
/// steps is a temporary annotated with its full remaining type,
/// `Box<Box<...>>` of depth n-k, so the emitted text is O(n^2), and the
/// bound is on time growth against output growth (#571): 12-15 at n=128
/// against output growth 14.4. A walk over every local's rendered type per
/// declared local (cubic) fails it at growth 36 against a bound of 24.
#[test]
fn nested_generic_type_scales_linearly() {
    assert_linear_in_output("nested generic type", 4, MAX_NESTING, nested_generic_type);
}

#[test]
fn generic_call_chain_scales_linearly() {
    assert_linear_up_to(
        "nested generic call chain",
        8,
        MAX_NESTING,
        generic_call_chain,
    );
}

#[test]
fn long_function_scales_linearly() {
    assert_linear("long function body", 64, long_function);
}

#[test]
fn function_call_ladder_scales_linearly() {
    assert_linear("functions calling each other", 16, function_call_ladder);
}

/// Each call is a block of its own, and its argument a reference that no later
/// block uses: the sharing analysis carried them all from block to block, which
/// made it quadratic.
#[test]
fn calls_with_lent_lists_scale_linearly() {
    assert_linear("calls with lent lists", 32, calls_with_lent_lists);
}

/// Each element is a view that is given back before the write after it, and each
/// write is a block of its own that ends the views of the list.
#[test]
fn elements_before_writes_scale_linearly() {
    assert_linear("elements read before writes", 32, elements_before_writes);
}

/// A dictionary of constants, which is one array in the generated program. What `rustc`
/// does with it is not measured here: `constant_literal_tests` holds that the program has
/// no code per entry.
#[test]
fn constant_dictionary_scales_linearly() {
    assert_linear("dictionary of constants", 64, constant_dictionary);
}
