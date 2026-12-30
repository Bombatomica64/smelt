//! The text `__doc__` has: the docstring as `CPython` 3.13 and later keep it,
//! without the indentation its lines share.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the lowering of each class and module asks for it"
)]

use ruff_python_ast::Stmt;

/// The docstring that `body` opens with.
pub(crate) fn of(body: &[Stmt]) -> Option<String> {
    let written = body
        .first()?
        .as_expr_stmt()?
        .value
        .as_string_literal_expr()?;
    Some(clean(written.value.to_str()))
}

/// `text` with its tabs expanded, its first line without its leading spaces,
/// and the others without those that all of them start with.
fn clean(text: &str) -> String {
    let expanded = expand_tabs(text);
    let mut lines = expanded.split('\n');
    let first = lines.next().unwrap_or_default().trim_start_matches(' ');
    let rest: Vec<&str> = lines.collect();
    let indent = |line: &str| {
        line.len()
            .saturating_sub(line.trim_start_matches(' ').len())
    };
    let shared = rest
        .iter()
        .filter(|line| !line.trim_start_matches(' ').is_empty())
        .map(|line| indent(line))
        .min()
        .unwrap_or(0);
    let mut cleaned = first.to_owned();
    for line in rest {
        cleaned.push('\n');
        cleaned.push_str(line.get(shared.min(indent(line))..).unwrap_or_default());
    }
    cleaned
}

/// `text` as `str.expandtabs()` gives it.
fn expand_tabs(text: &str) -> String {
    let mut expanded = String::with_capacity(text.len());
    let mut column = 0_usize;
    for letter in text.chars() {
        match letter {
            '\t' => {
                let width = 8_usize.saturating_sub(column % 8);
                expanded.extend(std::iter::repeat_n(' ', width));
                column = 0;
            }
            '\n' | '\r' => {
                expanded.push(letter);
                column = 0;
            }
            _ => {
                expanded.push(letter);
                column = column.saturating_add(1);
            }
        }
    }
    expanded
}
