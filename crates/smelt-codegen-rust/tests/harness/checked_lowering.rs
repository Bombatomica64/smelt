//! TypeScript lowering for the codegen tests. The transpiler always lowers
//! with the checker's facts; one checker per test, run in parallel, would not
//! fit in a runner's memory, so a fixture is lowered without them and again
//! with them when an overloaded call needs them (which overload it resolves to
//! is the checker's answer alone). Shared by the unit tests and the
//! integration-test binaries (`#[path]`).

use smelt_frontend_ts::{FrontendOptions, HirCtx, SmeltError, to_hir_with_options};
use smelt_hir::{FileId, ModuleId, Span};
use smelt_stdlib::DiagnosticCategory;
use smelt_ts_types::{SourceInput, TsTypeFacts, analyze};

/// Lower `source`, the program's only file, with the checker's facts when its
/// overloaded calls need them.
pub(crate) fn to_hir(
    source: &str,
    file: FileId,
    ctx: &mut HirCtx,
) -> Result<ModuleId, Vec<SmeltError>> {
    const PATH: &str = "src/main.ts";
    let mut trial = HirCtx::new();
    match to_hir_with_options(
        source,
        file,
        "<memory>",
        &mut trial,
        FrontendOptions::default(),
    ) {
        Err(errors)
            if errors
                .iter()
                .any(|error| error.code == SmeltError::CHECKER_FACTS_REQUIRED) =>
        {
            let facts = checker_facts(PATH, source, file)?;
            let options = FrontendOptions {
                ts_facts: Some(&facts),
                ..FrontendOptions::default()
            };
            to_hir_with_options(source, file, PATH, ctx, options)
        }
        _ => to_hir_with_options(source, file, "<memory>", ctx, FrontendOptions::default()),
    }
}

/// The checker's facts for `source`, the program's only file (`file`) at
/// `path`; a checker that cannot analyse it is a broken fixture, reported as
/// an internal error of the whole file.
fn checker_facts(path: &str, source: &str, file: FileId) -> Result<TsTypeFacts, Vec<SmeltError>> {
    analyze(vec![SourceInput::new(path, source)]).map_err(|error| {
        vec![SmeltError {
            code: "smelt::test-checker-failed",
            category: DiagnosticCategory::Internal,
            span: Span {
                file,
                start: 0,
                end: u32::try_from(source.len()).unwrap_or(u32::MAX),
            },
            message: format!("the checker could not analyse the fixture: {error}"),
            note: None,
        }]
    })
}
