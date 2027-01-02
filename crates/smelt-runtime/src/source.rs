//! The runtime's own source text, and how it is rendered into a generated crate.
//!
//! The emitter needs the *text* of the runtime, not the compiled symbols:
//! generated crates inline it rather than linking this crate (see the crate-level
//! docs). This module embeds each family file with [`include_str!`] and renders
//! its marked regions.
//!
//! # The marker language
//!
//! ```text
//! // @smelt:item NAME when EXPR    opens a region; `when EXPR` is optional
//! // @smelt:item-end               closes it
//! // @smelt:if EXPR                keeps the lines up to `else`/`end` when EXPR holds
//! // @smelt:else
//! // @smelt:end
//! // @smelt:slot NAME              the emitter supplies these lines
//! //= TEXT                         emits TEXT; the `else` arm the crate cannot compile
//! //~ NOTE                         for readers here, never emitted
//! /*@if EXPR*/TEXT/*@end*/         keeps part of one line when EXPR holds
//! ```
//!
//! An `EXPR` is `flag`, `!flag` or several joined by ` & `. Every flag is a name
//! the emitter answers. The compiled crate sees the all-flags-on text, because
//! each directive is a comment.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

/// Environment variable naming a runtime directory (`crates/smelt-runtime/src/runtime`)
/// whose `<name>.rs` files override the embedded runtime text at transpile time.
///
/// Only honored when compiled with `debug_assertions` enabled; release builds
/// always ignore this variable and use the embedded [`include_str!`] sources.
pub const RUNTIME_DIR_ENV: &str = "SMELT_RUNTIME_DIR";

/// Marker prefix that opens a named item region.
const ITEM_START: &str = "// @smelt:item ";

/// Marker line that closes an item region.
const ITEM_END: &str = "// @smelt:item-end";

/// Directive opening a conditional run of lines.
const IF: &str = "// @smelt:if ";

/// Directive switching a conditional run to its other arm.
const ELSE: &str = "// @smelt:else";

/// Directive closing a conditional run of lines.
const END: &str = "// @smelt:end";

/// Prefix every line directive starts with.
const DIRECTIVE: &str = "// @smelt:";

/// Directive naming lines the emitter supplies.
const SLOT: &str = "// @smelt:slot ";

/// Prefix of a note that is never emitted.
const NOTE: &str = "//~";

/// Prefix of emitted text the compiled crate does not see.
const ALTERNATE: &str = "//= ";

/// Opens an inline span.
const SPAN_IF: &str = "/*@if ";

/// Closes an inline span.
const SPAN_END: &str = "/*@end*/";

/// One runtime module's embedded source text.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct RuntimeModule {
    /// Path-like module name, for diagnostics (`value`, `value::list`, ...).
    pub name: &'static str,
    /// The module's full source text.
    pub source: &'static str,
}

/// Every runtime module whose source may contribute emitted items.
///
/// Kept as a private `static` behind a non-`const`, `#[inline(never)]` accessor
/// ([`modules`]) so `include_str!` bytes stay out of `libsmelt_runtime.rmeta`
/// (allowing `.rmeta`-keyed builds such as `corgi` to avoid invalidating
/// downstream crates when only runtime template text changes, while
/// [`RUNTIME_DIR_ENV`] skips rebuilding `smelt` altogether during local
/// runtime iteration).
///
/// Order is the order items are indexed in; it does not constrain emission
/// order, which the emitter's gate manifest fixes.
static EMBEDDED_MODULES: &[RuntimeModule] = &[
    RuntimeModule {
        name: "abort",
        source: include_str!("runtime/abort.rs"),
    },
    RuntimeModule {
        name: "accessor",
        source: include_str!("runtime/accessor.rs"),
    },
    RuntimeModule {
        name: "presence",
        source: include_str!("runtime/presence.rs"),
    },
    RuntimeModule {
        name: "stray",
        source: include_str!("runtime/stray.rs"),
    },
    RuntimeModule {
        name: "json_extras",
        source: include_str!("runtime/json_extras.rs"),
    },
    RuntimeModule {
        name: "array",
        source: include_str!("runtime/array.rs"),
    },
    RuntimeModule {
        name: "bigint",
        source: include_str!("runtime/bigint.rs"),
    },
    RuntimeModule {
        name: "binding",
        source: include_str!("runtime/binding.rs"),
    },
    RuntimeModule {
        name: "blob",
        source: include_str!("runtime/blob.rs"),
    },
    RuntimeModule {
        name: "blob_record",
        source: include_str!("runtime/blob_record.rs"),
    },
    RuntimeModule {
        name: "boxing",
        source: include_str!("runtime/boxing.rs"),
    },
    RuntimeModule {
        name: "builtin_member",
        source: include_str!("runtime/builtin_member.rs"),
    },
    RuntimeModule {
        name: "byte_buffer",
        source: include_str!("runtime/byte_buffer.rs"),
    },
    RuntimeModule {
        name: "callable_registry",
        source: include_str!("runtime/callable_registry.rs"),
    },
    RuntimeModule {
        name: "captures",
        source: include_str!("runtime/captures.rs"),
    },
    RuntimeModule {
        name: "cycle_collector",
        source: include_str!("runtime/cycle_collector.rs"),
    },
    RuntimeModule {
        name: "clock",
        source: include_str!("runtime/clock.rs"),
    },
    RuntimeModule {
        name: "console_format",
        source: include_str!("runtime/console_format.rs"),
    },
    RuntimeModule {
        name: "console_inspect",
        source: include_str!("runtime/console_inspect.rs"),
    },
    RuntimeModule {
        name: "console_object",
        source: include_str!("runtime/console_object.rs"),
    },
    RuntimeModule {
        name: "conversions",
        source: include_str!("runtime/conversions.rs"),
    },
    RuntimeModule {
        name: "crypto",
        source: include_str!("runtime/crypto.rs"),
    },
    RuntimeModule {
        name: "date",
        source: include_str!("runtime/date.rs"),
    },
    RuntimeModule {
        name: "zone",
        source: include_str!("runtime/zone.rs"),
    },
    RuntimeModule {
        name: "zone_old_names",
        source: include_str!("runtime/zone_old_names.rs"),
    },
    RuntimeModule {
        name: "locale_table",
        source: include_str!("runtime/locale_table.rs"),
    },
    RuntimeModule {
        name: "locale_pattern",
        source: include_str!("runtime/locale_pattern.rs"),
    },
    RuntimeModule {
        name: "locale_date",
        source: include_str!("runtime/locale_date.rs"),
    },
    RuntimeModule {
        name: "locale_options",
        source: include_str!("runtime/locale_options.rs"),
    },
    RuntimeModule {
        name: "locale_range",
        source: include_str!("runtime/locale_range.rs"),
    },
    RuntimeModule {
        name: "locale_zone",
        source: include_str!("runtime/locale_zone.rs"),
    },
    RuntimeModule {
        name: "locale_tag",
        source: include_str!("runtime/locale_tag.rs"),
    },
    RuntimeModule {
        name: "locale_format",
        source: include_str!("runtime/locale_format.rs"),
    },
    RuntimeModule {
        name: "date_text",
        source: include_str!("runtime/date_text.rs"),
    },
    RuntimeModule {
        name: "deep_eq",
        source: include_str!("runtime/deep_eq.rs"),
    },
    RuntimeModule {
        name: "erased_function",
        source: include_str!("runtime/erased_function.rs"),
    },
    RuntimeModule {
        name: "erased_method",
        source: include_str!("runtime/erased_method.rs"),
    },
    RuntimeModule {
        name: "event_emitter",
        source: include_str!("runtime/event_emitter.rs"),
    },
    RuntimeModule {
        name: "fetch_types",
        source: include_str!("runtime/fetch_types.rs"),
    },
    RuntimeModule {
        name: "field_store",
        source: include_str!("runtime/field_store.rs"),
    },
    RuntimeModule {
        name: "prototype_members",
        source: include_str!("runtime/prototype_members.rs"),
    },
    RuntimeModule {
        name: "for_in",
        source: include_str!("runtime/for_in.rs"),
    },
    RuntimeModule {
        name: "form_data",
        source: include_str!("runtime/form_data.rs"),
    },
    RuntimeModule {
        name: "function_object",
        source: include_str!("runtime/function_object.rs"),
    },
    RuntimeModule {
        name: "function_token",
        source: include_str!("runtime/function_token.rs"),
    },
    RuntimeModule {
        name: "generator",
        source: include_str!("runtime/generator.rs"),
    },
    RuntimeModule {
        name: "host_method",
        source: include_str!("runtime/host_method.rs"),
    },
    RuntimeModule {
        name: "host_module",
        source: include_str!("runtime/host_module.rs"),
    },
    RuntimeModule {
        name: "host_override",
        source: include_str!("runtime/host_override.rs"),
    },
    RuntimeModule {
        name: "host_value_erasure",
        source: include_str!("runtime/host_value_erasure.rs"),
    },
    RuntimeModule {
        name: "locale_erasure",
        source: include_str!("runtime/locale_erasure.rs"),
    },
    RuntimeModule {
        name: "http_server",
        source: include_str!("runtime/http_server.rs"),
    },
    RuntimeModule {
        name: "identity",
        source: include_str!("runtime/identity.rs"),
    },
    RuntimeModule {
        name: "js_map",
        source: include_str!("runtime/js_map.rs"),
    },
    RuntimeModule {
        name: "seen_container",
        source: include_str!("runtime/seen_container.rs"),
    },
    RuntimeModule {
        name: "live_container",
        source: include_str!("runtime/live_container.rs"),
    },
    RuntimeModule {
        name: "list_link",
        source: include_str!("runtime/list_link.rs"),
    },
    RuntimeModule {
        name: "js_set",
        source: include_str!("runtime/js_set.rs"),
    },
    RuntimeModule {
        name: "js_string",
        source: include_str!("runtime/js_string.rs"),
    },
    RuntimeModule {
        name: "absence",
        source: include_str!("runtime/absence.rs"),
    },
    RuntimeModule {
        name: "js_null",
        source: include_str!("runtime/js_null.rs"),
    },
    RuntimeModule {
        name: "json_indent",
        source: include_str!("runtime/json_indent.rs"),
    },
    RuntimeModule {
        name: "json_serde",
        source: include_str!("runtime/json_serde.rs"),
    },
    RuntimeModule {
        name: "key_eq",
        source: include_str!("runtime/key_eq.rs"),
    },
    RuntimeModule {
        name: "keyed_record",
        source: include_str!("runtime/keyed_record.rs"),
    },
    RuntimeModule {
        name: "variants",
        source: include_str!("runtime/variants.rs"),
    },
    RuntimeModule {
        name: "columns",
        source: include_str!("runtime/columns.rs"),
    },
    RuntimeModule {
        name: "list",
        source: include_str!("runtime/list.rs"),
    },
    RuntimeModule {
        name: "live_view",
        source: include_str!("runtime/live_view.rs"),
    },
    RuntimeModule {
        name: "math",
        source: include_str!("runtime/math.rs"),
    },
    RuntimeModule {
        name: "number_format",
        source: include_str!("runtime/number_format.rs"),
    },
    RuntimeModule {
        name: "object",
        source: include_str!("runtime/object.rs"),
    },
    RuntimeModule {
        name: "object_model",
        source: include_str!("runtime/object_model.rs"),
    },
    RuntimeModule {
        name: "open_record",
        source: include_str!("runtime/open_record.rs"),
    },
    RuntimeModule {
        name: "prim_set",
        source: include_str!("runtime/prim_set.rs"),
    },
    RuntimeModule {
        name: "promise",
        source: include_str!("runtime/promise.rs"),
    },
    RuntimeModule {
        name: "property_access",
        source: include_str!("runtime/property_access.rs"),
    },
    RuntimeModule {
        name: "py_call_binding",
        source: include_str!("runtime/py_call_binding.rs"),
    },
    RuntimeModule {
        name: "py_collections",
        source: include_str!("runtime/py_collections.rs"),
    },
    RuntimeModule {
        name: "py_exception",
        source: include_str!("runtime/py_exception.rs"),
    },
    RuntimeModule {
        name: "py_int",
        source: include_str!("runtime/py_int.rs"),
    },
    RuntimeModule {
        name: "py_range",
        source: include_str!("runtime/py_range.rs"),
    },
    RuntimeModule {
        name: "py_format",
        source: include_str!("runtime/py_format.rs"),
    },
    RuntimeModule {
        name: "py_held_call",
        source: include_str!("runtime/py_held_call.rs"),
    },
    RuntimeModule {
        name: "py_json",
        source: include_str!("runtime/py_json.rs"),
    },
    RuntimeModule {
        name: "py_memo",
        source: include_str!("runtime/py_memo.rs"),
    },
    RuntimeModule {
        name: "module_state",
        source: include_str!("runtime/module_state.rs"),
    },
    RuntimeModule {
        name: "py_text",
        source: include_str!("runtime/py_text.rs"),
    },
    RuntimeModule {
        name: "py_bytes",
        source: include_str!("runtime/py_bytes.rs"),
    },
    RuntimeModule {
        name: "py_path",
        source: include_str!("runtime/py_path.rs"),
    },
    RuntimeModule {
        name: "py_file",
        source: include_str!("runtime/py_file.rs"),
    },
    RuntimeModule {
        name: "py_system",
        source: include_str!("runtime/py_system.rs"),
    },
    RuntimeModule {
        name: "py_argparse",
        source: include_str!("runtime/py_argparse.rs"),
    },
    RuntimeModule {
        name: "py_process",
        source: include_str!("runtime/py_process.rs"),
    },
    RuntimeModule {
        name: "py_shutil",
        source: include_str!("runtime/py_shutil.rs"),
    },
    RuntimeModule {
        name: "py_re_syntax",
        source: include_str!("runtime/py_re_syntax.rs"),
    },
    RuntimeModule {
        name: "py_re",
        source: include_str!("runtime/py_re.rs"),
    },
    RuntimeModule {
        name: "py_tuple",
        source: include_str!("runtime/py_tuple.rs"),
    },
    RuntimeModule {
        name: "py_frozen_set",
        source: include_str!("runtime/py_frozen_set.rs"),
    },
    RuntimeModule {
        name: "py_dict_view",
        source: include_str!("runtime/py_dict_view.rs"),
    },
    RuntimeModule {
        name: "py_value",
        source: include_str!("runtime/py_value.rs"),
    },
    RuntimeModule {
        name: "py_value_ops",
        source: include_str!("runtime/py_value_ops.rs"),
    },
    RuntimeModule {
        name: "py_value_methods",
        source: include_str!("runtime/py_value_methods.rs"),
    },
    RuntimeModule {
        name: "py_wide",
        source: include_str!("runtime/py_wide.rs"),
    },
    RuntimeModule {
        name: "py_sort",
        source: include_str!("runtime/py_sort.rs"),
    },
    RuntimeModule {
        name: "py_str",
        source: include_str!("runtime/py_str.rs"),
    },
    RuntimeModule {
        name: "py_print",
        source: include_str!("runtime/py_print.rs"),
    },
    RuntimeModule {
        name: "py_repr",
        source: include_str!("runtime/py_repr.rs"),
    },
    RuntimeModule {
        name: "record",
        source: include_str!("runtime/record.rs"),
    },
    RuntimeModule {
        name: "reflection",
        source: include_str!("runtime/reflection.rs"),
    },
    RuntimeModule {
        name: "record_view",
        source: include_str!("runtime/record_view.rs"),
    },
    RuntimeModule {
        name: "regexp",
        source: include_str!("runtime/regexp.rs"),
    },
    RuntimeModule {
        name: "regexp_match",
        source: include_str!("runtime/regexp_match.rs"),
    },
    RuntimeModule {
        name: "slots",
        source: include_str!("runtime/slots.rs"),
    },
    RuntimeModule {
        name: "py_walk",
        source: include_str!("runtime/py_walk.rs"),
    },
    RuntimeModule {
        name: "sqlite",
        source: include_str!("runtime/sqlite.rs"),
    },
    RuntimeModule {
        name: "string_to_number",
        source: include_str!("runtime/string_to_number.rs"),
    },
    RuntimeModule {
        name: "strings",
        source: include_str!("runtime/strings.rs"),
    },
    RuntimeModule {
        name: "structured_clone",
        source: include_str!("runtime/structured_clone.rs"),
    },
    RuntimeModule {
        name: "structural_eq",
        source: include_str!("runtime/structural_eq.rs"),
    },
    RuntimeModule {
        name: "symbol",
        source: include_str!("runtime/symbol.rs"),
    },
    RuntimeModule {
        name: "symbol_keys",
        source: include_str!("runtime/symbol_keys.rs"),
    },
    RuntimeModule {
        name: "text_codec",
        source: include_str!("runtime/text_codec.rs"),
    },
    RuntimeModule {
        name: "this_channel",
        source: include_str!("runtime/this_channel.rs"),
    },
    RuntimeModule {
        name: "thrown",
        source: include_str!("runtime/thrown.rs"),
    },
    RuntimeModule {
        name: "py_task",
        source: include_str!("runtime/py_task.rs"),
    },
    RuntimeModule {
        name: "timers",
        source: include_str!("runtime/timers.rs"),
    },
    RuntimeModule {
        name: "test_checks",
        source: include_str!("runtime/test_checks.rs"),
    },
    RuntimeModule {
        name: "fast_check",
        source: include_str!("runtime/fast_check.rs"),
    },
    RuntimeModule {
        name: "integrity",
        source: include_str!("runtime/integrity.rs"),
    },
    RuntimeModule {
        name: "property_attributes",
        source: include_str!("runtime/property_attributes.rs"),
    },
    RuntimeModule {
        name: "to_string_tag",
        source: include_str!("runtime/to_string_tag.rs"),
    },
    RuntimeModule {
        name: "typed_array",
        source: include_str!("runtime/typed_array.rs"),
    },
    RuntimeModule {
        name: "unknown",
        source: include_str!("runtime/unknown.rs"),
    },
    RuntimeModule {
        name: "untyped_read",
        source: include_str!("runtime/untyped_read.rs"),
    },
    RuntimeModule {
        name: "uri",
        source: include_str!("runtime/uri.rs"),
    },
    RuntimeModule {
        name: "object_handle",
        source: include_str!("runtime/object_handle.rs"),
    },
    RuntimeModule {
        name: "error",
        source: include_str!("runtime/error.rs"),
    },
    RuntimeModule {
        name: "url",
        source: include_str!("runtime/url.rs"),
    },
    RuntimeModule {
        name: "value",
        source: include_str!("runtime/value.rs"),
    },
    RuntimeModule {
        name: "view_write_through",
        source: include_str!("runtime/view_write_through.rs"),
    },
    RuntimeModule {
        name: "widened_view",
        source: include_str!("runtime/widened_view.rs"),
    },
    RuntimeModule {
        name: "vitest_mock",
        source: include_str!("runtime/vitest_mock.rs"),
    },
    RuntimeModule {
        name: "test_runner",
        source: include_str!("runtime/test_runner.rs"),
    },
];

/// Reads every listed runtime module from `dir/<name>.rs`, preserving
/// [`EMBEDDED_MODULES`] order.
///
/// Fails loudly on any missing or unreadable file so a broken override never
/// silently falls back to stale embedded text.
fn read_runtime_dir(dir: &Path) -> Result<Vec<RuntimeModule>, String> {
    let texts = EMBEDDED_MODULES
        .iter()
        .map(|module| {
            let path = dir.join(format!("{}.rs", module.name));
            fs::read_to_string(&path).map_err(|error| {
                format!(
                    "{RUNTIME_DIR_ENV}={} failed to read `{}`: {error}",
                    dir.display(),
                    path.display()
                )
            })
        })
        .collect::<Result<Vec<String>, _>>()?;
    Ok(EMBEDDED_MODULES
        .iter()
        .zip(texts)
        .map(|(module, text)| RuntimeModule {
            name: module.name,
            source: text.leak(),
        })
        .collect())
}

/// Returns every runtime module whose source is indexed for emission.
///
/// In debug builds (`cfg!(debug_assertions)`), if [`RUNTIME_DIR_ENV`]
/// (`SMELT_RUNTIME_DIR`) is set to a non-empty path, reads each `<name>.rs`
/// file from that directory once per process instead of returning the embedded
/// [`include_str!`] sources. Release builds always ignore [`RUNTIME_DIR_ENV`].
///
/// # Panics
///
/// Panics in debug builds if [`RUNTIME_DIR_ENV`] is set to a directory that
/// does not exist or is missing any expected `<name>.rs` runtime file.
#[must_use]
#[inline(never)]
pub fn modules() -> &'static [RuntimeModule] {
    static OVERRIDE: OnceLock<Option<Vec<RuntimeModule>>> = OnceLock::new();
    OVERRIDE
        .get_or_init(|| {
            if !cfg!(debug_assertions) {
                return None;
            }
            let dir = env::var_os(RUNTIME_DIR_ENV).filter(|raw| !raw.is_empty())?;
            Some(read_runtime_dir(Path::new(&dir)).unwrap_or_else(|message| panic!("{message}")))
        })
        .as_deref()
        .unwrap_or(EMBEDDED_MODULES)
}

/// One marked region of a family file.
#[derive(Debug, Clone, Copy)]
struct Region {
    /// The region's text, excluding its marker lines.
    text: &'static str,
    /// The `when` expression of its opening marker, if any.
    when: Option<&'static str>,
}

/// Every region of every module, by name, in the order modules declare them.
fn regions() -> &'static HashMap<&'static str, Region> {
    static REGIONS: OnceLock<HashMap<&'static str, Region>> = OnceLock::new();
    REGIONS.get_or_init(|| {
        modules()
            .iter()
            .flat_map(|module| module_regions(module.source))
            .collect()
    })
}

/// One line that may hold a marker, a directive or a span.
struct MarkedLine<'a> {
    /// The offset of the line's first byte.
    start: usize,
    /// The offset just past the line, its newline included.
    end: usize,
    /// The line, without its newline.
    text: &'a str,
}

/// The character every marker, directive and span contains.
const MARK: char = '@';

/// The lines of `source` that contain [`MARK`], in order.
///
/// The runtime text has some 40,000 lines and every build reads all of them, so
/// the search is for the character, not line by line.
fn marked_lines(source: &str) -> impl Iterator<Item = MarkedLine<'_>> {
    let mut from = 0_usize;
    std::iter::from_fn(move || {
        let at = from.saturating_add(source.get(from..)?.find(MARK)?);
        let (before, after) = source.split_at_checked(at)?;
        let start = before
            .rfind('\n')
            .map_or(0, |newline| newline.saturating_add(1));
        let end = after.find('\n').map_or(source.len(), |newline| {
            at.saturating_add(newline).saturating_add(1)
        });
        from = end;
        let text = source.get(start..end)?.lines().next()?;
        Some(MarkedLine { start, end, text })
    })
}

/// The 1-based number of the line of `source` that starts at `start`.
fn line_number(source: &str, start: usize) -> usize {
    source
        .get(..start)
        .map_or(0, |before| before.lines().count())
        .saturating_add(1)
}

/// Splits one module's `source` into its regions.
///
/// A byte-offset slice of the embedded text, so an item's bytes are exactly the
/// bytes on disk.
fn module_regions(source: &'static str) -> Vec<(&'static str, Region)> {
    let mut regions = Vec::new();
    let mut open: Option<(&'static str, Option<&'static str>, usize)> = None;
    for line in marked_lines(source) {
        let trimmed = line.text.trim();
        if let Some(marker) = trimmed.strip_prefix(ITEM_START) {
            let (name, when) = parse_marker(marker);
            open = Some((name, when, line.end));
        } else if trimmed == ITEM_END
            && let Some((name, when, start)) = open.take()
            && let Some(text) = source.get(start..line.start)
        {
            regions.push((name, Region { text, when }));
        }
    }
    regions
}

/// Splits the text after `// @smelt:item ` into a name and a `when` expression.
fn parse_marker(marker: &'static str) -> (&'static str, Option<&'static str>) {
    match marker.split_once(" when ") {
        Some((name, when)) => (name.trim(), Some(when.trim())),
        None => (marker.trim(), None),
    }
}

/// Returns the raw marked text of the runtime item called `name`.
///
/// Directives are still in the text; [`render_item`] is what the emitter uses.
/// The result excludes the marker lines. `None` means no module declares a region
/// with that name, which the emitter treats as a hard error.
#[must_use]
pub fn item_source(name: &str) -> Option<&'static str> {
    regions().get(name).map(|region| region.text)
}

/// Returns the names of every item region, in module then source order.
#[must_use]
pub fn item_names() -> Vec<&'static str> {
    modules()
        .iter()
        .flat_map(|module| module_regions(module.source))
        .map(|(name, _)| name)
        .collect()
}

/// Returns every flag a marker, directive or span of any region names.
#[must_use]
pub fn flag_names() -> Vec<&'static str> {
    let mut names = Vec::new();
    let mut add = |expr: &'static str| {
        names.extend(
            expr.split('&')
                .map(|term| term.trim().trim_start_matches('!')),
        );
    };
    for region in regions().values() {
        if let Some(when) = region.when {
            add(when);
        }
        for line in region.text.lines() {
            if let Some(expr) = line.trim().strip_prefix(IF) {
                add(expr);
            }
            let mut rest = line;
            while let Some((_, after)) = rest.split_once(SPAN_IF) {
                let Some((expr, tail)) = after.split_once("*/") else {
                    break;
                };
                add(expr);
                rest = tail;
            }
        }
    }
    for entry in crate::order::ORDER {
        if let crate::order::Entry::Blank(expr) = entry {
            add(expr);
        }
    }
    names.sort_unstable();
    names.dedup();
    names
}

/// Answers an `EXPR` under `flags`.
#[must_use]
pub fn holds(expr: &str, flags: &dyn Fn(&str) -> bool) -> bool {
    expr.split('&').all(|term| {
        let term = term.trim();
        term.strip_prefix('!')
            .map_or_else(|| flags(term), |flag| !flags(flag))
    })
}

/// Whether the item called `name` is emitted under `flags`.
#[must_use]
pub fn item_enabled(name: &str, flags: &dyn Fn(&str) -> bool) -> bool {
    regions()
        .get(name)
        .is_some_and(|region| region.when.is_none_or(|when| holds(when, flags)))
}

/// One step of a rendered item.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderedPart<'a> {
    /// One or more whole lines of text, without the last one's newline. They
    /// borrow the item's text unless a span was resolved in them.
    Text(std::borrow::Cow<'a, str>),
    /// The emitter supplies the lines of this slot here.
    Slot(&'a str),
}

/// Why the runtime's markup cannot be rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MarkupError {
    /// No module declares an item of this name.
    UnknownItem(String),
    /// A marker, directive or span does not balance.
    Unbalanced {
        /// The module or item the defect is in.
        within: &'static str,
        /// The 1-based line, counted within `within`.
        line: usize,
        /// What does not balance.
        reason: &'static str,
    },
}

impl std::fmt::Display for MarkupError {
    /// Names the item, or the defect and where it is.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownItem(name) => write!(formatter, "smelt-runtime does not define `{name}`"),
            Self::Unbalanced {
                within,
                line,
                reason,
            } => {
                write!(
                    formatter,
                    "smelt-runtime markup in `{within}` line {line}: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for MarkupError {}

/// Checks that every item marker of one module's `source` balances: no region
/// opens inside another, every `item-end` closes one, every region is closed.
fn check_module(module: &'static str, source: &str) -> Result<(), MarkupError> {
    let mut open = false;
    for line in marked_lines(source) {
        let trimmed = line.text.trim();
        let unbalanced = |reason| MarkupError::Unbalanced {
            within: module,
            line: line_number(source, line.start),
            reason,
        };
        if trimmed.starts_with(ITEM_START) {
            if open {
                return Err(unbalanced("an item opens inside another item"));
            }
            open = true;
        } else if trimmed == ITEM_END {
            if !open {
                return Err(unbalanced("`item-end` closes no item"));
            }
            open = false;
        }
    }
    if open {
        return Err(MarkupError::Unbalanced {
            within: module,
            line: source.lines().count(),
            reason: "an item is never closed",
        });
    }
    Ok(())
}

/// Checks that the directives and spans of the region called `name` balance.
///
/// Rendering trusts this: a stray `end` would otherwise be ignored and a
/// missing one would make the rest of the item conditional, defects the
/// all-flags-on text the crate compiles cannot show.
fn check_region(name: &'static str, text: &str) -> Result<(), MarkupError> {
    // One entry per open `if`: whether its `else` was seen.
    let mut open: Vec<bool> = Vec::new();
    for line in marked_lines(text) {
        let unbalanced = |reason| MarkupError::Unbalanced {
            within: name,
            line: line_number(text, line.start),
            reason,
        };
        let trimmed = line.text.trim_start();
        if trimmed.starts_with(IF) {
            open.push(false);
        } else if trimmed == ELSE {
            match open.last_mut() {
                None => return Err(unbalanced("`else` without an open `if`")),
                Some(true) => return Err(unbalanced("a second `else` for one `if`")),
                Some(seen) => *seen = true,
            }
        } else if trimmed == END {
            if open.pop().is_none() {
                return Err(unbalanced("`end` without an open `if`"));
            }
        } else if trimmed.starts_with(DIRECTIVE) && !trimmed.starts_with(SLOT) {
            return Err(unbalanced("an unknown `@smelt:` directive"));
        } else if trimmed.starts_with(ALTERNATE) && !line.text.starts_with(ALTERNATE) {
            return Err(unbalanced("an indented `//= ` is emitted as a comment"));
        }
        check_spans(line.text).map_err(unbalanced)?;
    }
    if !open.is_empty() {
        return Err(MarkupError::Unbalanced {
            within: name,
            line: text.lines().count(),
            reason: "an `if` is never closed",
        });
    }
    Ok(())
}

/// Checks that every inline span of `line` opens with a complete
/// `/*@if EXPR*/`, closes with `/*@end*/` on the same line, and holds no
/// nested span.
fn check_spans(line: &str) -> Result<(), &'static str> {
    let mut rest = line;
    loop {
        let next_if = rest.find(SPAN_IF);
        let next_end = rest.find(SPAN_END);
        let Some(start) = next_if else {
            return if next_end.is_some() {
                Err("`/*@end*/` without an open `/*@if`")
            } else {
                Ok(())
            };
        };
        if next_end.is_some_and(|end| end < start) {
            return Err("`/*@end*/` without an open `/*@if`");
        }
        let after = rest
            .get(start.saturating_add(SPAN_IF.len())..)
            .unwrap_or_default();
        let Some((_, body)) = after.split_once("*/") else {
            return Err("a `/*@if` expression is not closed");
        };
        let Some((kept, tail)) = body.split_once(SPAN_END) else {
            return Err("a `/*@if` span has no `/*@end*/` on its line");
        };
        if kept.contains(SPAN_IF) {
            return Err("a `/*@if` span nests inside another");
        }
        rest = tail;
    }
}

/// Checks every module's markers and every region's directives and spans,
/// once; rendering refuses markup that fails.
///
/// # Errors
///
/// The first defect found, in module then source order.
pub fn check_markup() -> Result<(), MarkupError> {
    static CHECKED: OnceLock<Result<(), MarkupError>> = OnceLock::new();
    CHECKED
        .get_or_init(|| {
            for module in modules() {
                check_module(module.name, module.source)?;
                for (name, region) in module_regions(module.source) {
                    check_region(name, region.text)?;
                }
            }
            Ok(())
        })
        .clone()
}

/// Renders the item called `name` under `flags`, resolving every directive.
///
/// Whether the item is emitted at all is [`item_enabled`]'s question, not this
/// one's.
///
/// # Errors
///
/// [`MarkupError::UnknownItem`] when no module declares the item, and the
/// defect [`check_markup`] finds when any markup does not balance.
pub fn render_item(
    name: &str,
    flags: &dyn Fn(&str) -> bool,
) -> Result<Vec<RenderedPart<'static>>, MarkupError> {
    check_markup()?;
    let region = regions()
        .get(name)
        .ok_or_else(|| MarkupError::UnknownItem(name.to_owned()))?;
    let mut parts = Vec::new();
    // One entry per open `if`: whether its current arm is the live one.
    let mut arms: Vec<bool> = Vec::new();
    // Where the lines start that are emitted as they stand, up to this one: most
    // of the runtime is such lines, so they are copied together.
    let mut plain: Option<usize> = None;
    let mut end = 0_usize;
    for line in region.text.split_inclusive('\n') {
        let start = end;
        end = end.saturating_add(line.len());
        let is_live = arms.iter().all(|arm| *arm);
        if is_live && is_plain(line) {
            plain.get_or_insert(start);
            continue;
        }
        parts.extend(plain_part(region.text, plain.take(), start));
        let line = line.trim_end_matches('\n');
        let trimmed = line.trim_start();
        if let Some(expr) = trimmed.strip_prefix(IF) {
            arms.push(holds(expr, flags));
        } else if trimmed == ELSE {
            if let Some(arm) = arms.last_mut() {
                *arm = !*arm;
            }
        } else if trimmed == END {
            arms.pop();
        } else if !is_live || trimmed.starts_with(NOTE) {
            // A dead arm, or a note.
        } else if let Some(slot) = trimmed.strip_prefix(SLOT) {
            parts.push(RenderedPart::Slot(slot.trim()));
        } else {
            let text = line.strip_prefix(ALTERNATE).unwrap_or(line);
            parts.push(RenderedPart::Text(resolve_spans(text, flags)));
        }
    }
    parts.extend(plain_part(region.text, plain, end));
    Ok(parts)
}

/// Whether a live `line` is emitted as it stands.
fn is_plain(line: &str) -> bool {
    !line.contains(MARK)
        && !line.starts_with(ALTERNATE)
        && !line.trim_ascii_start().starts_with(NOTE)
}

/// The lines of `text` from `start`, if there are any, up to `end`.
fn plain_part(
    text: &'static str,
    start: Option<usize>,
    end: usize,
) -> Option<RenderedPart<'static>> {
    let lines = text.get(start?..end)?;
    let lines = lines.strip_suffix('\n').unwrap_or(lines);
    Some(RenderedPart::Text(std::borrow::Cow::Borrowed(lines)))
}

/// Resolves the inline spans of one line.
fn resolve_spans(
    line: &'static str,
    flags: &dyn Fn(&str) -> bool,
) -> std::borrow::Cow<'static, str> {
    if !line.contains(SPAN_IF) {
        return std::borrow::Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((before, after)) = rest.split_once(SPAN_IF) {
        out.push_str(before);
        let Some((expr, body)) = after.split_once("*/") else {
            rest = after;
            break;
        };
        let Some((kept, tail)) = body.split_once(SPAN_END) else {
            rest = body;
            break;
        };
        if holds(expr, flags) {
            out.push_str(kept);
        }
        rest = tail;
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::{
        ITEM_END, ITEM_START, RenderedPart, holds, item_enabled, item_names, item_source, modules,
        render_item,
    };

    /// Every marker opens exactly one region and every region is closed.
    #[test]
    fn every_item_marker_is_balanced() {
        for module in modules() {
            let starts = module
                .source
                .lines()
                .filter(|line| line.trim().starts_with(ITEM_START))
                .count();
            let ends = module
                .source
                .lines()
                .filter(|line| line.trim() == ITEM_END)
                .count();
            assert_eq!(
                starts, ends,
                "module {} has {starts} item markers and {ends} end markers",
                module.name
            );
        }
    }

    /// Every module's markers and every region's directives and spans balance,
    /// which is what rendering requires before it resolves any of them.
    #[test]
    fn every_region_markup_balances() {
        assert_eq!(super::check_markup(), Ok(()));
        for name in item_names() {
            let text = item_source(name).expect("listed item resolves");
            assert_eq!(super::check_region(name, text), Ok(()), "item {name}");
        }
    }

    /// The search for [`super::MARK`] finds the lines a read of every line finds,
    /// at the same offsets, and no marker is spelled without that character.
    #[test]
    fn marked_lines_are_the_lines_that_hold_a_mark() {
        use super::{DIRECTIVE, ELSE, END, IF, MARK, SLOT, SPAN_END, SPAN_IF};
        for marker in [
            ITEM_START, ITEM_END, DIRECTIVE, IF, ELSE, END, SLOT, SPAN_IF, SPAN_END,
        ] {
            assert!(marker.contains(MARK), "`{marker}` would never be found");
        }
        let edges = "@a\n@b\n\nc @ @\r\nplain\n  @last";
        for source in modules().iter().map(|module| module.source).chain([edges]) {
            let mut offset = 0;
            let mut expected = Vec::new();
            for line in source.split_inclusive('\n') {
                let start = offset;
                offset += line.len();
                if line.contains(MARK) {
                    expected.push((start, offset, line.lines().next().unwrap_or_default()));
                }
            }
            let found: Vec<_> = super::marked_lines(source)
                .map(|line| (line.start, line.end, line.text))
                .collect();
            assert_eq!(found, expected);
        }
    }

    /// Each imbalance the renderer could not see is rejected, with its line.
    #[test]
    fn unbalanced_directives_are_rejected() {
        let reason = |text: &str| match super::check_region("t", text) {
            Err(super::MarkupError::Unbalanced { line, reason, .. }) => Some((line, reason)),
            _ => None,
        };
        assert_eq!(
            reason("a\n// @smelt:end\n"),
            Some((2, "`end` without an open `if`"))
        );
        assert_eq!(
            reason("// @smelt:if f\nx\n"),
            Some((2, "an `if` is never closed"))
        );
        assert_eq!(
            reason("// @smelt:else\n"),
            Some((1, "`else` without an open `if`"))
        );
        assert_eq!(
            reason("// @smelt:if f\n// @smelt:else\n// @smelt:else\n// @smelt:end\n"),
            Some((3, "a second `else` for one `if`"))
        );
        assert_eq!(
            reason("// @smelt:iff f\n"),
            Some((1, "an unknown `@smelt:` directive"))
        );
        assert_eq!(
            reason("x /*@if f*/ y\n"),
            Some((1, "a `/*@if` span has no `/*@end*/` on its line"))
        );
        assert_eq!(
            reason("x /*@end*/\n"),
            Some((1, "`/*@end*/` without an open `/*@if`"))
        );
        assert_eq!(
            reason("/*@if f*/a/*@if g*/b/*@end*/c/*@end*/\n"),
            Some((1, "a `/*@if` span nests inside another"))
        );
        assert_eq!(
            reason("x /*@if f\n"),
            Some((1, "a `/*@if` expression is not closed"))
        );
        assert_eq!(
            reason(
                "// @smelt:if f\n// @smelt:if g\n// @smelt:else\n// @smelt:end\n// @smelt:end\nx/*@if a*/y/*@end*/\n"
            ),
            None
        );
    }

    /// Item markers balance per module: none opens inside another, none closes
    /// nothing, none is left open.
    #[test]
    fn unbalanced_item_markers_are_rejected() {
        let reason = |text: &str| match super::check_module("m", text) {
            Err(super::MarkupError::Unbalanced { reason, .. }) => Some(reason),
            _ => None,
        };
        assert_eq!(
            reason("// @smelt:item a\n// @smelt:item b\n"),
            Some("an item opens inside another item")
        );
        assert_eq!(
            reason("// @smelt:item-end\n"),
            Some("`item-end` closes no item")
        );
        assert_eq!(
            reason("// @smelt:item a\n"),
            Some("an item is never closed")
        );
        assert_eq!(reason("// @smelt:item a\n// @smelt:item-end\n"), None);
    }

    /// Item names are unique across modules, so lookup is unambiguous.
    #[test]
    fn item_names_are_unique() {
        let names = item_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            names.len(),
            "duplicate runtime item names in {names:?}"
        );
    }

    /// An item's name is the name of a Rust item its own text declares.
    ///
    /// This is what keeps a region's name honest: without it a marker could name
    /// `smelt_typo` while defining `smelt_real`, and the emitter would happily
    /// emit text under a name no call site matches.
    #[test]
    fn item_names_match_a_declaration_in_their_text() {
        for name in item_names() {
            // A region can open with an `impl` or a `use`, which declare no name of their own.
            if name.starts_with("impl_") || name.starts_with("use_") {
                continue;
            }
            let text = item_source(name).expect("indexed item must resolve");
            let declarations = [
                format!("fn {name}("),
                format!("fn {name}<"),
                format!("struct {name}"),
                format!("enum {name}"),
                format!("static {name}:"),
                format!("trait {name}"),
                format!("type {name}"),
                format!("const {name}:"),
                format!("static {name}"),
                format!("macro_rules! {name} "),
            ];
            assert!(
                declarations
                    .iter()
                    .any(|declaration| text.contains(declaration.as_str())),
                "item {name} declares none of {declarations:?}"
            );
        }
    }

    /// A region's `when` decides whether it is emitted at all.
    #[test]
    fn a_when_expression_gates_its_item() {
        assert!(
            item_enabled("smelt_next_object_id", &|flag| flag == "object_ids"),
            "the id helper is on when its flag is"
        );
        assert!(
            !item_enabled("smelt_next_object_id", &|_| false),
            "the id helper is off when its flag is"
        );
    }

    /// Expressions are conjunctions of flags and negated flags.
    #[test]
    fn expressions_hold_as_conjunctions() {
        let on = |flag: &str| flag == "a";
        assert!(holds("a", &on), "a plain flag");
        assert!(holds("!b", &on), "a negated flag");
        assert!(holds("a & !b", &on), "both terms hold");
        assert!(!holds("a & b", &on), "one term fails");
    }

    /// An inline span drops out without leaving its markers behind.
    #[test]
    fn spans_resolve_within_a_line() {
        let on = super::resolve_spans("x/*@if a*/ y/*@end*/ z", &|_| true);
        let off = super::resolve_spans("x/*@if a*/ y/*@end*/ z", &|_| false);
        assert_eq!(on, "x y z", "a true span keeps its text");
        assert_eq!(off, "x z", "a false span drops its text");
    }

    /// A name with no region resolves to `None` instead of empty text.
    #[test]
    fn unknown_item_does_not_resolve() {
        assert!(
            item_source("smelt_not_a_runtime_item").is_none(),
            "an unknown item name must not resolve"
        );
    }

    /// Item text excludes its marker lines and ends with a newline.
    #[test]
    fn item_text_excludes_markers() {
        let text = item_source("smelt_next_object_id").expect("object id helper is indexed");
        assert!(
            !text.contains("@smelt:item"),
            "marker lines leaked into item text: {text}"
        );
        assert!(text.ends_with('\n'), "item text must end with a newline");
    }

    /// Emitted regions must not reference module-relative paths.
    ///
    /// The emitted crate has one flat module, so `crate::` / `super::` inside a
    /// region would compile here and break every generated crate.
    ///
    /// The one exception is `use super::*;` as the first line of a module the
    /// SAME item declares (`SmeltPropKey`'s sealing module): there `super` is
    /// the flat module itself, here and in a generated crate alike.
    #[test]
    fn item_text_has_no_module_relative_paths() {
        for name in item_names() {
            let parts = render_item(name, &|_| true).expect("indexed item must resolve");
            let mut opened_module = false;
            let texts = parts.iter().filter_map(|part| match part {
                RenderedPart::Text(text) => Some(text.lines()),
                RenderedPart::Slot(_) => None,
            });
            for line in texts.flatten() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if line.trim_start().starts_with("mod ") && line.trim_end().ends_with('{') {
                    opened_module = true;
                    continue;
                }
                if opened_module && line.trim() == "use super::*;" {
                    opened_module = false;
                    continue;
                }
                opened_module = false;
                for forbidden in ["crate::", "super::", "self::"] {
                    assert!(
                        !line.contains(forbidden),
                        "item {name} references `{forbidden}`, which does not exist in a generated crate: {line}"
                    );
                }
            }
        }
    }

    /// Disk loading reads every declared `<name>.rs` in order and reflects edits
    /// on disk rather than returning the embedded text.
    #[test]
    fn runtime_dir_reads_every_module_from_disk() {
        let dir = std::env::temp_dir().join(format!(
            "smelt-runtime-dir-test-{}-{}",
            std::process::id(),
            super::EMBEDDED_MODULES.len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp runtime dir");

        let sentinel = "// live-reload sentinel\n";
        for (index, module) in super::EMBEDDED_MODULES.iter().enumerate() {
            let content = if index == 0 { sentinel } else { module.source };
            std::fs::write(dir.join(format!("{}.rs", module.name)), content)
                .expect("write temp runtime module");
        }

        let loaded = super::read_runtime_dir(&dir);
        let _ = std::fs::remove_dir_all(&dir);

        let loaded = loaded.expect("temp runtime directory must contain every declared module");
        assert_eq!(
            loaded.len(),
            super::EMBEDDED_MODULES.len(),
            "disk module count must match embedded module count"
        );
        for (index, (embedded, on_disk)) in super::EMBEDDED_MODULES
            .iter()
            .zip(loaded.iter())
            .enumerate()
        {
            assert_eq!(
                on_disk.name, embedded.name,
                "disk module name must match embedded order"
            );
            let expected = if index == 0 {
                sentinel
            } else {
                embedded.source
            };
            assert_eq!(
                on_disk.source, expected,
                "disk source for runtime module `{}` must match file on disk",
                embedded.name
            );
        }
    }

    /// A broken `SMELT_RUNTIME_DIR` override fails loudly instead of silently
    /// falling back to stale embedded text.
    #[test]
    fn runtime_dir_errors_loudly_when_missing_dir_or_file() {
        let missing =
            std::env::temp_dir().join(format!("smelt-runtime-missing-test-{}", std::process::id()));
        let error = super::read_runtime_dir(&missing)
            .expect_err("nonexistent SMELT_RUNTIME_DIR must return an error");
        assert!(
            error.contains(super::RUNTIME_DIR_ENV),
            "error should name {}: {error}",
            super::RUNTIME_DIR_ENV
        );
        assert!(
            error.contains("abort.rs"),
            "error should identify the missing file: {error}"
        );
    }
}
