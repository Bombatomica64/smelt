//! A read of a module binding that Smelt cannot prove assigned whenever it
//! runs, at a type without `undefined`, is refused (`SmeltError::absent_read`,
//! `docs/null-and-undefined.md`); a proven read, and a read at a type that
//! admits `undefined`, are not.

use super::*;

/// Lower `source` as the transpiler does a module: with the checker's facts,
/// and its declarations and references recorded first, so the early-read
/// analysis has run.
fn lower_module(source: &str, ctx: &mut HirCtx) -> Result<ModuleId, Vec<SmeltError>> {
    let path = "main.ts";
    let facts = smelt_ts_types::analyze(vec![smelt_ts_types::SourceInput::new(path, source)])
        .map_err(|error| {
            vec![SmeltError::internal(
                smelt_hir::Span::new(FileId(0), 0, 0),
                error.to_string(),
            )]
        })?;
    record_module_declarations(source, FileId(0), path, ctx);
    record_module_references(source, FileId(0), path, ctx);
    ctx.find_early_reads([path], &[]);
    let options = FrontendOptions {
        ts_facts: Some(&facts),
        ..FrontendOptions::default()
    };
    to_hir_with_options(source, FileId(0), path, ctx, options)
}

/// The first refusal of `source`, as the 1-based `(line, column)` of the read
/// and the message.
fn refusal(source: &str) -> Result<((usize, usize), String), String> {
    let mut ctx = HirCtx::new();
    let errors = lower_module(source, &mut ctx)
        .err()
        .ok_or_else(|| format!("expected a refusal of:\n{source}"))?;
    ensure!(
        errors
            .iter()
            .all(|error| error.code == "smelt::absent-read"),
        "other errors than the refusal: {errors:?}"
    );
    let error = errors
        .iter()
        .min_by_key(|error| error.span.start)
        .ok_or("no error")?;
    let start = usize::try_from(error.span.start).map_err(|e| e.to_string())?;
    let before = source.get(..start).unwrap_or_default();
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |newline| newline + 1) + 1;
    Ok(((line, column), error.message.clone()))
}

/// Lower `source`, which must not be refused.
fn accepted(source: &str) -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)
        .map(|_| ())
        .map_err(|errors| format!("unexpected refusal: {errors:?}"))
}

/// The refusal message of a read of `name` declared at `declared`.
fn message(name: &str, (line, column): (usize, usize), reason: &str) -> String {
    format!(
        "cannot prove `{name}` (declared at line {line}, column {column}) is assigned whenever \
         this read runs: {reason}"
    )
}

#[test]
fn a_hoisted_var_read_before_its_declaration_runs_is_refused() -> Result<(), String> {
    ensure_eq!(
        refusal(ts!(
            "function f(): number { return x; }\nconsole.log(f());\nvar x = 5;\nconsole.log(f());\n"
        ))?,
        (
            (1, 31),
            message(
                "x",
                (3, 5),
                "the statement at line 2 runs it on a path that has not assigned it yet"
            )
        )
    );
    Ok(())
}

/// A `var` written in a block is the module binding a top-level `var` is
/// (`lowering::module_vars`): a function reading it before the block runs is
/// refused, once both branches have run it is proven.
#[test]
fn a_block_var_read_before_its_block_runs_is_refused() -> Result<(), String> {
    ensure_eq!(
        refusal(ts!(
            "function f(): number { return y; }\nconsole.log(f());\n\
             if (Date.now() > 0) { var y = 1; } else { var y = 2; }\nconsole.log(f());\n"
        ))?,
        (
            (1, 31),
            message(
                "y",
                (3, 27),
                "the statement at line 2 runs it on a path that has not assigned it yet"
            )
        )
    );
    accepted(ts!(
        "if (Date.now() > 0) { var y = 1; } else { var y = 2; }\nfunction f(): number { return y; }\nconsole.log(f());\n"
    ))
}

/// A `for` head's `var` initializer runs once, before the loop's first test:
/// a function called after the loop reads the binding assigned.
#[test]
fn a_for_head_var_read_after_the_loop_is_proven() -> Result<(), String> {
    accepted(ts!(
        "for (var i = 0; i < 3; i++) { }\nfunction f(): number { return i; }\nconsole.log(f());\n"
    ))
}

#[test]
fn a_let_read_before_its_first_assignment_is_refused() -> Result<(), String> {
    ensure_eq!(
        refusal(ts!(
            "let total: number;\nfunction report(): number { return total; }\n\
             console.log(report());\ntotal = 3;\n"
        ))?,
        (
            (2, 36),
            message(
                "total",
                (1, 5),
                "the statement at line 3 runs it on a path that has not assigned it yet"
            )
        )
    );
    Ok(())
}

#[test]
fn a_reader_stored_or_passed_before_the_assignment_is_refused() -> Result<(), String> {
    let named = |line: usize| {
        format!(
            "`{}` is used as a value, so code Smelt does not follow can call it from line \
             {line} on, and the binding is not assigned on every path to there",
            "reader"
        )
    };
    ensure_eq!(
        refusal(ts!("function reader(): number { return w; }\n\
             const handlers: Array<() => number> = [reader];\n\
             console.log(handlers[0]!());\nvar w = 9;\n"))?,
        ((1, 36), message("w", (4, 5), &named(3)))
    );
    ensure_eq!(
        refusal(ts!(
            "function reader(): number { return x; }\nconsole.log([1].map(reader));\nvar x = 5;\n"
        ))?,
        ((1, 36), message("x", (3, 5), &named(2)))
    );
    Ok(())
}

#[test]
fn a_call_on_one_branch_before_the_assignment_is_refused() -> Result<(), String> {
    ensure_eq!(
        refusal(ts!(
            "function f(): number { return x; }\nconst c: boolean = Date.now() > 0;\n\
             if (c) console.log(f());\nvar x = 5;\n"
        ))?,
        (
            (1, 31),
            message(
                "x",
                (4, 5),
                "the statement at line 3 runs it on a path that has not assigned it yet"
            )
        )
    );
    Ok(())
}

#[test]
fn an_assignment_on_some_paths_only_is_refused() -> Result<(), String> {
    ensure_eq!(
        refusal(ts!(
            "let x: number;\nconst c: boolean = Date.now() > 0;\nif (c) { x = 1; }\n\
             function f(): number { return x; }\nconsole.log(f());\n"
        ))?,
        (
            (4, 31),
            message(
                "x",
                (1, 5),
                "the statement at line 5 runs it on a path that has not assigned it yet"
            )
        )
    );
    ensure_eq!(
        refusal(ts!("let label: string;\nconst names: string[] = [];\n\
             for (const s of names) { label = s; }\n\
             function lab(): string { return label; }\nconsole.log(lab());\n"))?,
        (
            (4, 33),
            message(
                "label",
                (1, 5),
                "the statement at line 5 runs it on a path that has not assigned it yet"
            )
        )
    );
    Ok(())
}

#[test]
fn an_exported_reader_of_a_binding_the_body_does_not_assign_is_refused() -> Result<(), String> {
    ensure_eq!(
        refusal(ts!(
            "let level: number;\nexport function setLevel(n: number): void { level = n; }\n\
             export function getLevel(): number { return level; }\n"
        ))?,
        (
            (3, 45),
            message(
                "level",
                (1, 5),
                "`getLevel` is exported, so code outside the program can call it once every \
                 module has run, and the binding is not assigned on every path by then"
            )
        )
    );
    Ok(())
}

#[test]
fn early_reads_passed_to_a_parameter_or_as_a_record_are_refused() -> Result<(), String> {
    let (_, passed) = refusal(ts!("function twice(n: number): number { return n * 2; }\n\
         function f(): number { return twice(x); }\nconsole.log(f());\nvar x = 5;\n"))?;
    ensure!(passed.starts_with("cannot prove `x`"));
    let (_, record) = refusal(ts!(
        "function g(): Record<string, number> { return r; }\nconsole.log(g());\n\
         var r: Record<string, number> = { a: 1 };\n"
    ))?;
    ensure!(record.starts_with("cannot prove `r`"));
    Ok(())
}

#[test]
fn reads_that_run_after_the_assignment_are_accepted() -> Result<(), String> {
    accepted(ts!(
        "let x: number;\nx = 3;\nfunction f(): number { return x; }\nconsole.log(f());\n"
    ))?;
    accepted(ts!(
        "let y: number;\nfunction g(): number { return y; }\ny = 7;\nconsole.log(g());\n"
    ))?;
    accepted(ts!(
        "let level: number;\nexport function setLevel(n: number): void { level = n; }\n\
         export function getLevel(): number { return level; }\nsetLevel(3);\n\
         console.log(getLevel());\n"
    ))
}

#[test]
fn early_reads_at_a_type_admitting_undefined_are_accepted() -> Result<(), String> {
    accepted(ts!(
        "function f(): number | undefined { return x; }\nconsole.log(f());\n\
         var x: number | undefined = 5;\n"
    ))?;
    accepted(ts!(
        "function show(): void { console.log(x, typeof x, x === undefined); }\nshow();\nvar x = 5;\n"
    ))
}

/// The line and column of the first read of `name` in `source`, after
/// `after`.
fn read_at(source: &str, after: &str, name: &str) -> (usize, usize) {
    let from = source.find(after).unwrap_or(0) + after.len();
    let start = source
        .get(from..)
        .and_then(|rest| rest.find(name))
        .map_or(0, |offset| from + offset);
    let before = source.get(..start).unwrap_or_default();
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |newline| newline + 1) + 1;
    (line, column)
}

#[test]
fn a_literal_argument_the_callee_writes_proves_nothing() -> Result<(), String> {
    // The callee rewrites its parameter before testing it, plainly or by a
    // compound write in a loop: the literal the call passes no longer decides
    // the test, so neither arm is known.
    for source in [
        ts!("let z: number;\n\
             function setZ(flag: boolean): void { flag = !flag; if (flag) { z = 1; } }\n\
             setZ(true);\nfunction getZ(): number { return z; }\nconsole.log(getZ());\n"),
        ts!("let w: number;\n\
             function setW(n: number): void { for (let i = 0; i < 3; i++) { n -= 1; } \
             if (n === 3) { w = 1; } }\n\
             setW(3);\nfunction getW(): number { return w; }\nconsole.log(getW());\n"),
    ] {
        let (at, message) = refusal(source)?;
        ensure_eq!(at, read_at(source, "(): number { return ", ""));
        ensure!(
            message.ends_with(
                "the statement at line 5 runs it on a path that has not assigned it yet"
            ),
            "{message}"
        );
    }
    Ok(())
}

#[test]
fn an_unproven_read_is_refused_wherever_its_value_is_taken() -> Result<(), String> {
    // An object or array element, a builtin's argument, a local, a value read
    // through a class field or method, an arrow, and the operators whose
    // lowering does not handle `undefined` as Node does: none is a place where
    // the absent value is kept, so each is refused at the read.
    let header = "function f(): void { ";
    let footer = " }\nf();\nvar x: number = 5;\nvar s: string = \"t\";\n";
    // Each body, with the text that starts at the refused read.
    for (body, read) in [
        ("const o = { n: x }; console.log(o.n);", "x }"),
        ("const arr: number[] = [x]; console.log(arr[0]);", "x]"),
        ("console.log(Math.max(x, 0));", "x, 0"),
        ("const y = x; console.log(y);", "x;"),
        ("console.log(s + 1);", "s + 1"),
        ("console.log(x + s);", "x + s"),
        ("console.log(s < \"b\");", "s <"),
        ("console.log(x && 3);", "x &&"),
        ("console.log(-x);", "x)"),
        ("console.log(x ** 2);", "x **"),
        ("console.log([x].length);", "x]"),
    ] {
        let source = format!("{header}{body}{footer}");
        let column = header.len() + body.find(read).unwrap_or_default() + 1;
        let (at, message) = refusal(&source)?;
        ensure!(
            at == (1, column),
            "{body}: refused at {at:?}, not (1, {column})"
        );
        ensure!(message.starts_with("cannot prove `"), "{body}: {message}");
    }
    for source in [
        ts!("class K { v: number = x; }\nconsole.log(new K().v);\nvar x = 5;\n"),
        ts!("class K { get(): number { return x; } }\nconsole.log(new K().get());\nvar x = 5;\n"),
        ts!("const get = (): number => x;\nconsole.log(get());\nvar x = 5;\n"),
    ] {
        let ((line, _), message) = refusal(source)?;
        ensure_eq!(line, 1);
        ensure!(
            message.starts_with("cannot prove `x` (declared at line 3"),
            "{message}"
        );
    }
    Ok(())
}

#[test]
fn an_unproven_read_in_a_context_defined_on_undefined_is_accepted() -> Result<(), String> {
    accepted(ts!("function f(): void {\n\
         console.log(typeof x, x === undefined, x != null, `${x}`, String(x), x);\n\
         console.log(x + 1, x - 1, x * 2, x / 2, x % 2, x > 0, x | 0, x + \"a\", \"a\" + s);\n\
         console.log(!x, x ? 1 : 2, x ?? 7, s || \"d\");\n\
         if (s) { console.log(s); }\n\
         try { console.log(s.length); } catch { console.log(\"thrown\"); }\n\
         }\nf();\nvar x: number = 5;\nvar s: string = \"t\";\n"))
}

/// An `async` initializer: awaited, its whole body has run; not awaited, only
/// what it surely assigns before anything can throw or wait (proof 2).
#[test]
fn an_async_initializer_proves_what_has_run_when_the_read_runs() -> Result<(), String> {
    let get = "function get(): number { return y; }\n";
    accepted(&format!(
        "export {{}};\nlet y: number;\nasync function init(): Promise<void> {{ await Promise.resolve(); y = 1; }}\n\
         {get}await init();\nconsole.log(get());\n"
    ))?;
    accepted(&format!(
        "export {{}};\nlet y: number;\nasync function init(): Promise<void> {{ y = 2; await Promise.resolve(); }}\n\
         {get}const pending = init();\nconsole.log(get());\nawait pending;\n"
    ))?;
    accepted(&format!(
        "export {{}};\nlet y: number;\nlet z: string;\n\
         async function initY(): Promise<void> {{ await Promise.resolve(); y = 3; }}\n\
         const initZ = async (): Promise<void> => {{ await Promise.resolve(); z = \"z\"; }};\n\
         {get}function getZ(): string {{ return z; }}\n\
         await Promise.all([initY(), initZ()]);\nconsole.log(get(), getZ());\n"
    ))?;
    Ok(())
}

/// What an `async` initializer leaves unproven is refused: a read before the
/// promise is awaited of what it assigns after an `await` or after code that
/// may throw (the throw rejects the promise, and the caller goes on), an
/// assignment on one branch, an error caught around the `await`, a
/// parameter that can throw before the body starts, and a write of a `let`
/// before its declaration has run (which throws).
#[test]
fn what_an_async_initializer_may_not_have_assigned_is_refused() -> Result<(), String> {
    let get = "function get(): number { return y; }\n";
    let statement = |line: usize| {
        format!("the statement at line {line} runs it on a path that has not assigned it yet")
    };
    for (source, at) in [
        (
            format!(
                "export {{}};\nlet y: number;\nasync function init(): Promise<void> {{ await Promise.resolve(); y = 1; }}\n\
                 {get}const pending = init();\nconsole.log(get());\nawait pending;\n"
            ),
            6,
        ),
        (
            format!(
                "export {{}};\nlet y: number;\nfunction fail(): void {{ throw new Error(\"no\"); }}\n\
                 async function init(): Promise<void> {{ fail(); y = 1; await Promise.resolve(); }}\n\
                 {get}const pending = init();\nconsole.log(get());\npending.catch(() => {{}});\n"
            ),
            7,
        ),
        (
            format!(
                "export {{}};\nlet y: number;\nasync function init(flag: boolean): Promise<void> {{ if (flag) {{ y = 1; }} }}\n\
                 {get}await init(Date.now() < 0);\nconsole.log(get());\n"
            ),
            6,
        ),
        (
            format!(
                "export {{}};\nlet y: number;\n\
                 async function init(): Promise<void> {{ if (Date.now() > 0) {{ throw new Error(\"no\"); }} y = 1; }}\n\
                 {get}try {{ await init(); }} catch {{ console.log(\"caught\"); }}\nconsole.log(get());\n"
            ),
            6,
        ),
        // A parameter's default, or a destructured parameter, runs before the
        // body and can throw, which rejects the promise before the first
        // assignment.
        (
            format!(
                "export {{}};\nvar y: number;\nfunction boom(): number {{ throw new Error(\"p\"); }}\n\
                 async function init(p: number = boom()): Promise<void> {{ y = 2; await null; console.log(p); }}\n\
                 {get}const pending = init();\npending.catch(() => {{}});\nconsole.log(get());\n"
            ),
            8,
        ),
        (
            format!(
                "export {{}};\nvar y: number;\nconst options: {{ size: number }} = JSON.parse(\"null\");\n\
                 async function init({{ size }}: {{ size: number }}): Promise<void> {{ y = 2; await null; console.log(size); }}\n\
                 {get}const pending = init(options);\npending.catch(() => {{}});\nconsole.log(get());\n"
            ),
            8,
        ),
        // `Promise.allSettled` goes on whether or not an initializer rejected.
        (
            format!(
                "export {{}};\nlet y: number;\n\
                 async function init(): Promise<void> {{ if (Date.now() > 0) {{ throw new Error(\"no\"); }} y = 1; }}\n\
                 {get}await Promise.allSettled([init()]);\nconsole.log(get());\n"
            ),
            6,
        ),
    ] {
        ensure_eq!(
            refusal(&source)?,
            (
                read_at(&source, "function get", "y"),
                message("y", (2, 5), &statement(at))
            )
        );
    }
    let early = "export {};\nasync function init(): Promise<void> { y = 1; await Promise.resolve(); }\n\
                 const pending = init();\nlet y: number;\n\
                 function get(): number { return y; }\nconsole.log(get());\n\
                 pending.catch(() => { console.log(\"rejected\"); });\n";
    ensure_eq!(
        refusal(early)?,
        (
            read_at(early, "function get", "y"),
            message("y", (4, 5), &statement(6))
        )
    );
    Ok(())
}

/// A `const` holding an arrow or a function expression is followed like a
/// function declaration (proof 2); a `let` holding one may be reassigned, so
/// a call of it proves nothing.
#[test]
fn a_const_function_is_followed_and_a_let_one_is_not() -> Result<(), String> {
    accepted(
        "let y: number;\nconst set = (v: number): void => { y = v; };\n\
         const setTwice = function (v: number): void { set(v * 2); };\n\
         function get(): number { return y; }\nset(7);\nconsole.log(get());\nsetTwice(4);\nconsole.log(get());\n",
    )?;
    let reassigned = "let y: number;\nlet set = (v: number): void => { y = v; };\n\
                      function get(): number { return y; }\n\
                      set = (v: number): void => { console.log(v); };\nset(7);\nconsole.log(get());\n";
    ensure_eq!(
        refusal(reassigned)?,
        (
            read_at(reassigned, "function get", "y"),
            message(
                "y",
                (1, 5),
                "the statement at line 6 runs it on a path that has not assigned it yet"
            )
        )
    );
    Ok(())
}

/// A function stored or registered before the assignment and called after
/// it: storing runs nothing (proof 4).
#[test]
fn a_function_stored_before_the_assignment_and_called_after_it_is_accepted() -> Result<(), String> {
    accepted(ts!("function reader(): number { return w; }\n\
         const handlers: Array<() => number> = [reader];\nvar w = 9;\n\
         console.log(handlers[0]!());\n"))?;
    accepted(ts!(
        "let y: number;\nconst listeners: Array<() => void> = [];\n\
         function on(listener: () => void): void { listeners.push(listener); }\n\
         function show(): number { return y; }\non(() => { console.log(show()); });\n\
         function twice(): number { return y * 2; }\n\
         on(() => { console.log(twice()); });\ny = 3;\n\
         for (const listener of listeners) { listener(); }\n"
    ))
}

/// A callee that may call what it is handed at once, a collection that can
/// be given a method of its own, or an `await` before the assignment: the
/// function may run there.
#[test]
fn a_function_that_may_run_before_the_assignment_is_refused() -> Result<(), String> {
    let named = |function: &str, line: usize| {
        format!(
            "`{function}` is used as a value, so code Smelt does not follow can call it from \
             line {line} on, and the binding is not assigned on every path to there"
        )
    };
    ensure_eq!(
        refusal(ts!(
            "let y: number;\nfunction on(listener: () => number): void { console.log(listener()); }\nfunction show(): number { return y; }\non(show);\ny = 3;\n"
        ))?,
        ((3, 34), message("y", (1, 5), &named("show", 4)))
    );
    ensure_eq!(
        refusal(ts!(
            "let y: number;\nconst listeners: Array<() => number> = [];\n\
             function on(listener: () => number): void { listeners.push(listener); }\n\
             function show(): number { return y; }\non(show);\n\
             listeners.forEach((listener) => console.log(listener()));\ny = 3;\n"
        ))?,
        ((4, 34), message("y", (1, 5), &named("show", 6)))
    );
    ensure_eq!(
        refusal(ts!(
            "let y: number;\nconst listeners: Array<() => number> = [];\n\
             listeners.push = (...items: Array<() => number>): number => items[0]!();\n\
             function show(): number { return y; }\nlisteners.push(show);\ny = 3;\n"
        ))?,
        ((4, 34), message("y", (1, 5), &named("show", 5)))
    );
    ensure_eq!(
        refusal(ts!(
            "export {};\nlet y: number;\nlet stored: (() => number) | undefined;\n\
             function show(): number { return y; }\nstored = show;\n\
             await null;\ny = 3;\nconsole.log(stored());\n"
        ))?,
        ((4, 34), message("y", (2, 5), &named("show", 6)))
    );
    ensure_eq!(
        refusal(ts!(
            "let y: number;\nconst listeners: Array<() => void> = [];\n\
             function on(listener: () => void): void { listeners.push(listener); }\n\
             function show(): number { return y; }\non(() => { console.log(show()); });\n\
             listeners.forEach((listener) => listener());\ny = 3;\n"
        ))?,
        (
            (4, 34),
            message(
                "y",
                (1, 5),
                "the statement at line 6 runs it on a path that has not assigned it yet"
            )
        )
    );
    Ok(())
}

/// A loop whose body runs at least once assigns what its first iteration
/// does; one that may run zero times, or leave before the assignment, does
/// not (proof 1).
#[test]
fn a_loop_assigns_only_when_its_first_iteration_surely_assigns() -> Result<(), String> {
    accepted(ts!(
        "let total: number;\nfor (const n of [4, 5]) { total = n; }\n\
         function report(): number { return total; }\nconsole.log(report());\n"
    ))?;
    accepted(ts!(
        "let last: number;\nfor (let i = 0; i < 3; i++) { last = i; }\n\
         function report(): number { return last; }\nconsole.log(report());\n"
    ))?;
    let refused = |head: &str| {
        format!(
            "let total: number;\n{head}\nfunction report(): number {{ return total; }}\n\
             console.log(report());\n"
        )
    };
    for head in [
        "for (const n of [] as number[]) { total = n; }",
        "for (let i = 0; i < 0; i++) { total = i; }",
        "for (const n of [4, 5]) { if (n > 3) { break; } total = n; }",
        "for (const n of [4, 5]) { if (n > 3) { continue; } total = n; }",
    ] {
        ensure_eq!(
            refusal(&refused(head))?,
            (
                (3, 36),
                message(
                    "total",
                    (1, 5),
                    "the statement at line 4 runs it on a path that has not assigned it yet"
                )
            )
        );
    }
    Ok(())
}
