//! A read that can find a module binding `undefined` where its type does not
//! admit `undefined` is refused (`SmeltError::absent_read`,
//! `docs/null-and-undefined.md`), and a read that cannot is not.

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
    ctx.find_early_reads([path]);
    let options = FrontendOptions {
        ts_facts: Some(&facts),
        ..FrontendOptions::default()
    };
    to_hir_with_options(source, FileId(0), path, ctx, options)
}

/// The refusals of `source`, each as `(start, message)`.
fn absent_reads(source: &str) -> Result<Vec<(u32, String)>, String> {
    let mut ctx = HirCtx::new();
    let errors = lower_module(source, &mut ctx)
        .err()
        .ok_or_else(|| "expected the program to be refused".to_owned())?;
    let refusals: Vec<_> = errors
        .iter()
        .filter(|error| error.code == "smelt::absent-read")
        .map(|error| (error.span.start, error.message.clone()))
        .collect();
    ensure!(
        refusals.len() == errors.len(),
        "other errors than the refusal: {errors:?}"
    );
    Ok(refusals)
}

/// Lower `source`, which must not be refused.
fn accepted(source: &str) -> Result<(), String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)
        .map(|_| ())
        .map_err(|errors| format!("unexpected refusal: {errors:?}"))
}

#[test]
fn a_hoisted_var_read_before_its_declaration_runs_is_refused() -> Result<(), String> {
    let source = ts!("function f(): number { return x; }\nconsole.log(f());\nvar x = 5;\n");
    let refusals = absent_reads(source)?;
    let at = u32::try_from(source.find("x;").unwrap_or(0)).map_err(|e| e.to_string())?;
    ensure_eq!(
        refusals,
        vec![(
            at,
            "`x` (declared at line 3, column 5) can be read here before it is assigned: the \
             read finds `undefined`, which the type it is read at does not admit"
                .to_owned()
        )]
    );
    Ok(())
}

#[test]
fn a_let_read_before_its_first_assignment_is_refused() -> Result<(), String> {
    let source =
        ts!("let x: number;\nfunction f(): number { return x; }\nconsole.log(f());\nx = 3;\n");
    let refusals = absent_reads(source)?;
    let at = u32::try_from(source.find("x; }").unwrap_or(0)).map_err(|e| e.to_string())?;
    let [(start, message)] = refusals.as_slice() else {
        return Err(format!("expected one refusal, got {refusals:?}"));
    };
    ensure_eq!(*start, at);
    ensure!(message.starts_with("`x` (declared at line 1, column 5)"));
    Ok(())
}

#[test]
fn an_early_read_passed_to_a_typed_parameter_is_refused() -> Result<(), String> {
    let source = ts!("function twice(n: number): number { return n * 2; }\n\
         function f(): number { return twice(x); }\nconsole.log(f());\nvar x = 5;\n");
    ensure_eq!(absent_reads(source)?.len(), 1);
    Ok(())
}

#[test]
fn an_early_record_read_is_refused() -> Result<(), String> {
    let source = ts!(
        "function g(): Record<string, number> { return r; }\nconsole.log(g());\n\
         var r: Record<string, number> = { a: 1 };\n"
    );
    ensure_eq!(absent_reads(source)?.len(), 1);
    Ok(())
}

#[test]
fn reads_that_run_after_the_assignment_are_accepted() -> Result<(), String> {
    accepted(ts!(
        "let x: number;\nx = 3;\nfunction f(): number { return x; }\nconsole.log(f());\n"
    ))?;
    accepted(ts!(
        "let y: number;\nfunction g(): number { return y; }\ny = 7;\nconsole.log(g());\n"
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
