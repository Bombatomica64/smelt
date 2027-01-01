//! Every `&*` the emitter writes into generated Rust is a reviewed one.
//!
//! A `JsString` has no `Deref`: the runtime reaches its view through
//! `SmeltJsText::as_js_str`, which a `&*` spelling skips. That spelling is
//! text to this crate, so it compiles here and fails only in the generated
//! crate a program reaches it from (`smelt_sum += &*smelt_add_text(..)` broke
//! three corpora this way). This test lists each `&*` in the crate's string
//! literals with what it dereferences, so a new one is a reviewed choice and
//! never a JavaScript string.

#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "a lexical scan whose every offset is a cursor bounded by the text it walks"
)]

use std::path::Path;

/// Each reviewed `&*`, as `(file, the literal text from the `&*` on)`, with
/// what it dereferences. None is a `JsString`.
const REVIEWED: &[(&str, &str)] = &[
    // A `Ref`/`RefMut` guard of a `RefCell`.
    ("structural_view.rs", "&*{cell}.borrow()))"),
    ("weak_receiver.rs", "&*smelt_capture_{name}.borrow());"),
    ("class_polymorphism.rs", "&*{guard}))"),
    ("class_widening.rs", "&*smelt_source))"),
    // The function in a method's slot, read under the slot's guard.
    (
        "class_widening.rs",
        "&*self.source.{read}()).unwrap_or_else(|| {{ {seen} }})",
    ),
    ("class_widening.rs", "&*self.source.{read}(), &{own}) }}"),
    // The cell in the `Rc` of a handle, whose traits share a method name.
    ("class_widening.rs", "&*self.source.0)"),
    ("reference_storage.rs", "&*self.0.borrow(), formatter)"),
    ("record_cell.rs", "&*self.{REST}.borrow(), formatter) }} }}"),
    ("console_inspect_prelude.rs", "&*{read}.value()"),
    // A parameter the function writes into, a `&mut T` (`RustExpr::unique_reference`).
    ("rust.rs", "&*{}"),
    // A borrowed function, whose address is the adapter's.
    ("counted_calls.rs", "&*{}).cast::<()>() as usize)"),
    // A function given to one of Python's library functions, shared or borrowed.
    ("py_library.rs", "&*{}"),
    // An `Rc` of a class's shared state, borrowed as the trait object.
    ("class_polymorphism.rs", "&*self.0)"),
    ("reference_storage.rs", "&*self.0, formatter)"),
    // An `Rc` of a record's cell, the receiver of a computed property's accessor or what
    // the case of a view holds.
    ("cases.rs", "&*self"),
    ("cases.rs", "&**smelt_viewed"),
    // The `Rc` in a union's arm that holds the union itself, borrowed as what it holds.
    ("shared_arms.rs", "&**{bound}"),
    // An `Rc<dyn Fn ..>` callback handle, borrowed as `&dyn Fn`.
    ("function_adapter.rs", "&*{}"),
    ("function_adapter.rs", "&*({})"),
    ("callback_handle.rs", "&*{place_expr}"),
    ("function_name.rs", "&*{})"),
    ("function_name.rs", "&*{}.callback)"),
    // A boxed error or panic payload (`Box<dyn Error>`, `Box<dyn Any>`).
    ("throw.rs", "&*{error_text})"),
    ("startup.rs", "&*smelt_error).into());"),
    ("async_op.rs", "&*smelt_error)); }} }})); () }}"),
    ("async_op.rs", "&*{payload})"),
    ("async_op.rs", "&*smelt_error)"),
    ("calls.rs", "&*__smelt_panic)"),
    ("thrown.rs", "&*{})"),
    ("thrown.rs", "&*{panic_text})"),
    // A `SmeltRegExp`'s `source` and `flags`, which are `String`s.
    ("field_access.rs", "&*{receiver_text}.source)"),
    ("field_access.rs", "&*{receiver_text}.flags)"),
];

/// Every string literal of a Rust source file, as `(line, contents)`, with
/// escapes left as written. Comments, char literals and lifetimes are skipped.
fn string_literals(text: &str) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let line_of = |at: usize| text[..at].matches('\n').count() + 1;
    let mut literals = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &text[at..];
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            at += rest.find("*/").map_or(rest.len(), |end| end + 2);
        } else if bytes[at] == b'r'
            && (at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_'))
            && rest[1..].trim_start_matches('#').starts_with('"')
        {
            let hashes = rest[1..].len() - rest[1..].trim_start_matches('#').len();
            let open = 1 + hashes + 1;
            let closer = format!("\"{}", "#".repeat(hashes));
            let end = rest[open..]
                .find(&closer)
                .map_or(rest.len(), |end| open + end);
            literals.push((line_of(at), &rest[open..end]));
            at += (end + closer.len()).min(rest.len());
        } else if bytes[at] == b'"' {
            let mut end = 1;
            while end < rest.len() && bytes[at + end] != b'"' {
                end += if bytes[at + end] == b'\\' { 2 } else { 1 };
            }
            let close = end.min(rest.len());
            literals.push((line_of(at), &rest[1..close]));
            at += close + 1;
        } else if bytes[at] == b'\'' {
            // A char literal (`'"'`, `'\''`, `'é'`) or a lifetime (`'a`).
            let after = &rest[1..];
            if let Some(escaped) = after.strip_prefix('\\') {
                at += 2 + escaped.find('\'').map_or(escaped.len(), |end| end + 1);
            } else if let Some(ch) = after.chars().next()
                && after[ch.len_utf8()..].starts_with('\'')
            {
                at += 1 + ch.len_utf8() + 1;
            } else {
                at += 1;
            }
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    literals
}

/// Each `&*` in the string literals of the `.rs` files under `dir` (its
/// `tests` directories aside), as `(file name, line, text from the `&*` on)`.
fn derefs(dir: &Path, out: &mut Vec<(String, usize, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        if path.is_dir() {
            if name != "tests" {
                derefs(&path, out);
            }
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "rs") || name.ends_with("_tests.rs")
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (line, literal) in string_literals(&text) {
            for (offset, _) in literal.match_indices("&*") {
                out.push((
                    name.clone(),
                    line + literal[..offset].matches('\n').count(),
                    literal[offset..].to_owned(),
                ));
            }
        }
    }
}

/// No emitter template writes a `&*` beyond the reviewed ones, and every
/// reviewed one is still written.
#[test]
fn every_emitted_deref_is_reviewed() {
    let mut found = Vec::new();
    derefs(Path::new("src"), &mut found);
    let unreviewed = found
        .iter()
        .filter(|(file, _, text)| !REVIEWED.contains(&(file.as_str(), text.as_str())))
        .map(|(file, line, text)| format!("{file}:{line}: {text}"))
        .collect::<Vec<_>>();
    assert!(
        unreviewed.is_empty(),
        "an emitted `&*` that is not reviewed; a `JsString` has no `Deref` (use \
         `SmeltJsText::as_js_str` or a plain `&`), and anything else goes in REVIEWED \
         with what it dereferences:\n{}",
        unreviewed.join("\n")
    );
    let stale = REVIEWED
        .iter()
        .filter(|(file, text)| {
            !found
                .iter()
                .any(|(found_file, _, found_text)| found_file == file && found_text == text)
        })
        .map(|(file, text)| format!("{file}: {text}"))
        .collect::<Vec<_>>();
    assert!(
        stale.is_empty(),
        "REVIEWED entries no template writes any more:\n{}",
        stale.join("\n")
    );
}

/// The lexer finds literals of each shape and skips what is not one.
#[test]
fn the_literal_scan_sees_each_shape() {
    fn contents(text: &str) -> Vec<&str> {
        string_literals(text)
            .into_iter()
            .map(|(_, body)| body)
            .collect()
    }
    assert_eq!(
        contents(r#"f("a&*b", 'x', '"', '\'', "c\"d")"#),
        ["a&*b", r#"c\"d"#]
    );
    assert_eq!(
        contents("let r = r#\"x \" y\"#; // \"no\"\n/* \"no\" */ \"z\""),
        ["x \" y", "z"]
    );
    assert_eq!(
        contents("fn f<'a>(s: &'a str) -> &'a str { s } \"after\""),
        ["after"]
    );
    assert_eq!(contents("let ch = 'é'; \"after\""), ["after"]);
    assert_eq!(contents("let sr = 1; \"q\""), ["q"]);
}
