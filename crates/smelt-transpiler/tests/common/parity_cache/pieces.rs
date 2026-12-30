//! What a generated program is made of, to tell which of many changed programs
//! show something no program that passed had.
//!
//! An edit to the compiler changes hundreds of programs in few ways. Its pieces
//! are what they have in common: an item of the runtime is one, word for word, and
//! so is the shape of a line of the program, without the names, numbers and texts
//! the source chose. A few programs that together hold every new piece show each
//! way the edit changed them (`scripts/parity_pick.py`).

use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::{self, Write as _},
    path::Path,
};

use sha2::{Digest as _, Sha256};

use super::{collect_files_recursive, open_locked};

/// Starts the comment line that ends the runtime text of a generated crate.
const RUNTIME_END: &str = "// @smelt:prelude-end";

/// Words a shape keeps besides Smelt's own names: Rust's, and the types of its
/// standard library that generated code spells.
const KEPT_WORDS: &[&str] = &[
    "Box", "Cell", "Err", "None", "Ok", "Option", "Rc", "RefCell", "Result", "Self", "Some",
    "String", "Vec", "as", "async", "await", "bool", "break", "char", "const", "continue", "dyn",
    "else", "enum", "extern", "f64", "false", "fn", "for", "i32", "i64", "if", "impl", "in", "let",
    "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "static", "str",
    "struct", "super", "trait", "true", "type", "u32", "u64", "u8", "unsafe", "use", "usize",
    "where", "while",
];

/// The pieces of the generated crate at `crate_dir`, each as a short hash.
pub(super) fn of_crate(crate_dir: &Path) -> io::Result<HashSet<String>> {
    let mut pieces = BTreeSet::new();
    for (path, bytes) in
        collect_files_recursive(crate_dir, &["target", super::SPECIALIZATION_RECORDS])?
    {
        let text = String::from_utf8_lossy(&bytes);
        if path == "Cargo.toml" {
            pieces.extend(
                text.lines()
                    .filter(|line| line.contains(" = {") || line.contains(" = \""))
                    .filter(|line| !line.starts_with("name "))
                    .map(str::to_owned),
            );
        } else if Path::new(&path)
            .extension()
            .is_some_and(|kind| kind == "rs")
        {
            let (runtime, program) = text.split_once(RUNTIME_END).unwrap_or(("", &text));
            pieces.extend(items(runtime));
            pieces.extend(program.lines().filter_map(shape));
        }
    }
    Ok(pieces
        .iter()
        .map(|piece| hex::encode(&Sha256::digest(piece)[..8]))
        .collect())
}

/// The top-level items of `runtime` with their attributes, without comment lines.
fn items(runtime: &str) -> Vec<String> {
    let mut items = vec![String::new()];
    let mut in_body = false;
    for line in runtime
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
    {
        let attribute = line.starts_with('#');
        if in_body && (attribute || line.starts_with(|first: char| first.is_ascii_alphabetic())) {
            items.push(String::new());
            in_body = false;
        }
        in_body |= !attribute && !line.trim().is_empty();
        if let Some(item) = items.last_mut() {
            item.push_str(line.trim_end());
            item.push('\n');
        }
    }
    items
}

/// `line` with each name the program chose as `x`, each number as `0` and each text
/// as `""`; nothing for a blank or a comment line.
fn shape(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("//") {
        return None;
    }
    let mut shape = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
        let length = if first == '"' {
            text_length(rest)
        } else if is_word(first) {
            rest.find(|ch| !is_word(ch)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (token, after) = rest.split_at(length);
        shape.push_str(match first {
            '"' => "\"\"",
            '0'..='9' => "0",
            _ if is_word(first) && !is_kept(token) => "x",
            _ => token,
        });
        rest = after;
    }
    Some(shape)
}

/// Length of the string literal `text` starts with, or of all of it when the
/// literal goes on in the next line.
fn text_length(text: &str) -> usize {
    let mut escaped = false;
    for (at, ch) in text.char_indices().skip(1) {
        match ch {
            '"' if !escaped => return at.saturating_add(1),
            '\\' => escaped = !escaped,
            _ => escaped = false,
        }
    }
    text.len()
}

/// Whether a shape keeps `word`: Rust's own, or a name of Smelt's runtime.
fn is_kept(word: &str) -> bool {
    let is_runtime = |prefix: &str| {
        word.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    };
    KEPT_WORDS.binary_search(&word).is_ok() || is_runtime("smelt") || is_runtime("js")
}

/// The pieces listed in the file at `path`, none when there is no such file.
pub(super) fn read(path: &Path) -> HashSet<String> {
    fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Adds to the file at `path` those of `pieces` it does not list.
pub(super) fn add(path: &Path, pieces: &HashSet<String>) -> io::Result<()> {
    let mut file = open_locked(path)?;
    let listed = read(path);
    let new: String = pieces
        .difference(&listed)
        .flat_map(|piece| [piece.as_str(), "\n"])
        .collect();
    file.write_all(new.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::super::{TestResult, ensure, ensure_eq};
    use super::*;

    /// A shape says how a line is built and not what the source called things.
    #[test]
    fn a_shape_forgets_only_what_the_source_chose() -> TestResult {
        ensure(KEPT_WORDS.is_sorted(), "KEPT_WORDS must be sorted")?;
        for (line, expected) in [
            (
                "    let total = smelt_add(price_2, 1.5);",
                Some("let x = smelt_add(x, 0.0);"),
            ),
            (
                r#"print(&JsString::from("a \"b\" // c"), 'é');"#,
                Some(r#"x(&JsString::x(""), 'x');"#),
            ),
            (r#"let open = "goes on"#, Some(r#"let x = """#)),
            ("// source: /tmp/a/main.ts", None),
            ("   ", None),
        ] {
            ensure_eq(&shape(line).as_deref(), &expected, line)?;
        }
        Ok(())
    }

    /// An item is one piece with its attributes, whatever comments stand around it.
    #[test]
    fn a_runtime_item_is_one_piece() -> TestResult {
        let text =
            "// one\n#[derive(Clone)]\npub struct A {\n    // in\n    b: u8,\n}\nfn c() {\n}\n";
        ensure_eq(
            &items(text),
            &vec![
                "#[derive(Clone)]\npub struct A {\n    b: u8,\n}\n".to_owned(),
                "fn c() {\n}\n".to_owned(),
            ],
            "items",
        )
    }
}
