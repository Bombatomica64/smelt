//! Which loops the marks `@parallel` of a module speak of ([`smelt_hir::marks`]).
//!
//! A mark stands above a statement, and speaks of the loops in it that are in no other loop:
//! the `for` and `while` statements, the comprehensions, and the sorts.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root reads this private module"
)]

use ruff_python_ast::token::TokenKind;
use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{Expr, Stmt};
use ruff_python_parser::Parsed;
use ruff_text_size::{Ranged, TextRange};
use smelt_hir::FileId;
use smelt_hir::marks::{MarkedLoop, ParallelMark, ParallelMarks};

use crate::helpers::range_to_span;

/// The marks of a module, which is `text` and was read as `parsed`.
pub(crate) fn read<T>(
    parsed: &Parsed<T>,
    body: &[Stmt],
    text: &str,
    file: FileId,
) -> Vec<ParallelMark> {
    let Some(marks) = ParallelMarks::of(file, text) else {
        return Vec::new();
    };
    let mut reader = Marked { file, marks };
    reader.visit_body(body);
    let tokens = parsed.tokens().iter();
    let comments = tokens.filter(|token| token.kind() == TokenKind::Comment);
    reader
        .marks
        .finish(comments.map(|token| (token.start().to_u32(), token.end().to_u32())))
}

/// Finds what a mark stands above.
struct Marked<'text> {
    /// The file.
    file: FileId,
    /// What was found.
    marks: ParallelMarks<'text>,
}

impl<'a> Visitor<'a> for Marked<'_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        let file = self.file;
        self.marks.visit(statement.start().to_u32(), || {
            let mut loops = Loops {
                file,
                found: Vec::new(),
            };
            loops.visit_stmt(statement);
            loops.found
        });
        visitor::walk_stmt(self, statement);
    }
}

/// Collects the loops that are in no other one.
struct Loops {
    /// The file.
    file: FileId,
    /// Those found.
    found: Vec<MarkedLoop>,
}

impl Loops {
    /// Adds the loop that begins at `at` and whose turns are written in `body`.
    fn add(&mut self, at: TextRange, body: TextRange, is_sort: bool) {
        self.found.push(MarkedLoop {
            at: range_to_span(self.file, at),
            body: range_to_span(self.file, body),
            is_sort,
        });
    }

    /// Adds the loop `range` whose turns run the statements `body`.
    fn add_block(&mut self, range: TextRange, body: &[Stmt]) {
        let (Some(first), Some(last)) = (body.first(), body.last()) else {
            return;
        };
        self.add(range, TextRange::new(first.start(), last.end()), false);
    }
}

impl<'a> Visitor<'a> for Loops {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::For(own) => self.add_block(own.range, &own.body),
            Stmt::While(own) => self.add_block(own.range, &own.body),
            _ => visitor::walk_stmt(self, statement),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::ListComp(_) | Expr::SetComp(_) | Expr::DictComp(_) | Expr::Generator(_) => {
                self.add(expr.range(), expr.range(), false);
            }
            Expr::Call(call)
                if matches!(&*call.func, Expr::Name(name) if name.id == "sorted")
                    || matches!(&*call.func, Expr::Attribute(own) if own.attr.as_str() == "sort") =>
            {
                self.add(expr.range(), expr.range(), true);
            }
            _ => visitor::walk_expr(self, expr),
        }
    }
}
