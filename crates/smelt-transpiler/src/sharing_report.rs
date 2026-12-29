//! The report of [`smelt_mir::sharing`]: which values handed on need a copy.

use std::path::Path;

use crate::{CliResult, lowering};

/// Lowers `manifest` to optimized MIR and renders the numbers as JSON.
pub(crate) fn sharing_report(manifest: &Path, library: bool) -> CliResult<String> {
    let config = crate::config_parser::parse_path(manifest)?;
    let krate = lowering::ManifestLowering::for_manifest(&config, manifest)?
        .check()?
        .into_measured()
        .lower()?
        .krate;
    let mir = lowering::lower_to_optimized_mir(&krate)?;
    let shared = smelt_codegen_rust::handle_classes(&mir)?;
    let measured = smelt_mir::sharing::measure(&mir, &shared, library);
    let mut text = serde_json::to_string_pretty(&measured)?;
    text.push('\n');
    Ok(text)
}
