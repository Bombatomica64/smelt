//! The published JavaScript of a package under the types of its declarations.

use crate::published_module_text;

/// Requires each `(javascript, declarations, text)` to be written as `text`.
fn ensure_written(cases: &[(&str, &str, &str)]) -> Result<(), String> {
    for (javascript, declarations, expected) in cases {
        let written = published_module_text(javascript, Some(declarations));
        ensure!(
            written.starts_with(expected),
            "`{javascript}` under `{declarations}` is\n{written}\nand not\n{expected}"
        );
    }
    Ok(())
}

/// Each parameter and result has its declared type where the code writes it, and what no
/// declaration names is untyped.
#[test]
fn functions_are_typed_where_they_are_written() -> Result<(), String> {
    ensure_written(&[
        (
            "export function f(a, b) { return a; }",
            "export declare function f(a: number, b?: string): number;",
            "export function f(a: number, b?: string): number { return a; }",
        ),
        (
            "export const f = a => a;",
            "export declare const f: <T>(a: T) => T;",
            "export const f = <T>(a: T): T => a;",
        ),
        (
            "function own(a, ...b) { return a; }",
            "export {};",
            "function own(a: any, ...b: any[])",
        ),
        // One of the package's own calls gives more than is declared.
        (
            "export function f(a, seen) { return a; }",
            "export declare function f(a: number): number;",
            "export function f(a: number, seen?: any): number",
        ),
        (
            "export function f(a, b, ...c) { return a; }",
            "export declare function f(...all: string[]): string;",
            "export function f(a?: (string[])[number], b?: (string[])[number], ...c: string[]): string",
        ),
    ])
}

/// A function declared more than once, or with more parameters than its code names, is
/// called as declared: its signatures stand before it.
#[test]
fn signatures_the_code_does_not_show_are_overloads() -> Result<(), String> {
    ensure_written(&[
        (
            "export function f(a) { return a; }",
            "export declare function f(a: number): number;\nexport declare function f(a: string): string;",
            "export function f(a: number): number; export function f(a: string): string; export function f(a: any): any { return a; }",
        ),
        (
            "export function sum() { return arguments.length; }",
            "export declare function sum(a: number, b: number): number;",
            "export function sum(a: number, b: number): number; export function sum(): any { return arguments.length; }",
        ),
    ])
}

/// A line of the code stays the line it is, and a text that does not parse stays itself.
#[test]
fn lines_of_the_code_stay() -> Result<(), String> {
    let javascript = "let a;\nexport function f(x) {\n  return x;\n}\n";
    let declarations =
        "export declare function f(\n  x: number, // one\n): number;\nexport interface P { a: 1 }";
    let written = published_module_text(javascript, Some(declarations));
    let lines: Vec<_> = written.lines().collect();
    ensure_eq!(lines.get(2).copied(), Some("  return x;"));
    ensure!(
        written.contains("interface P { a: 1 }"),
        "the types of the module are missing:\n{written}"
    );
    ensure_eq!(
        published_module_text("let = ;", Some(declarations)),
        "let = ;".to_owned()
    );
    Ok(())
}
