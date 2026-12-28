//! A closure's body and a function's are written by one walker.

use super::*;

/// Bodies of `(x: number) => string`, one per kind of control flow.
const BODIES: &[&str] = &[
    r#"const y = x > 1 ? "a" : "b"; return y + x;"#,
    r#"let t = ""; for (let i = 0; i < x; i++) { if (i === 2) continue; if (i > 4) break; t += i; } return t;"#,
    r#"for (const c of "abc") { if (c === "b") { return c + x; } } return "none";"#,
    r#"switch (x) { case 1: return "one"; case 2: case 3: return "few"; default: return "many"; }"#,
    r#"let n = x; while (n > 0) { n -= 2; if (n === 1) { return "odd"; } } return "even";"#,
    r#"try { if (x > 2) { throw new Error("big"); } return "ok"; } catch (e) { return (e as Error).message; }"#,
    r#"let t = "s"; outer: for (let i = 0; i < x; i++) { for (let j = 0; j < 3; j++) { if (j === i) continue outer; if (j > 1) break outer; t += j; } } return t;"#,
];

/// Rule (#472): the same source gives the same Rust in a function and in a
/// closure. Only the name of the parameter differs, and the last `return`, which
/// is the value of a closure's body.
///
/// Both are called with a fraction: a function only ever given integers takes
/// its parameter as one.
#[test]
fn a_closure_body_is_the_one_a_function_has() {
    for body in BODIES {
        let source = source_for(&format!(
            "function named(x: number): string {{ {body} }}\n\
             function made(): (x: number) => string {{\n\
             return (x: number): string => {{ {body} }};\n}}\n\
             console.log(named(0.5), made()(0.5));\n"
        ));
        let named = rust_fn(&source, "named");
        let made = rust_fn(&source, "made");
        let own = named
            .split_once("{\n")
            .and_then(|(_, rest)| rest.strip_suffix("\n}"));
        let closure = made
            .split_once("|closure_arg_0: f64| {\n")
            .and_then(|(_, rest)| rest.split_once("\n});"))
            .map(|(inner, _)| inner.replace("closure_arg_0", "x"));
        let expected = own.map(|text| match text.rsplit_once("return ") {
            Some((before, value)) if !value.contains('\n') => {
                format!("{before}{}", value.trim_end_matches(';'))
            }
            _ => text.to_owned(),
        });
        assert!(expected.is_some(), "{source}");
        assert_eq!(closure, expected, "{body}");
    }
}
