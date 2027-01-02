//! Which loops the marks `@parallel` of a module speak of ([`smelt_hir::marks`]).
//!
//! A mark stands above a statement or a method of a class, and speaks of the loops in it that
//! are in no other loop: the `for` and `while` statements, and the calls of a method that an
//! array calls its argument with.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root reads this private module"
)]

use oxc::ast::ast::{CallExpression, Expression, MethodDefinition, Program, Statement};
use oxc::ast_visit::{Visit, walk};
use oxc::span::{GetSpan as _, Span as Written};
use smelt_hir::marks::{MarkedLoop, ParallelMark, ParallelMarks};
use smelt_hir::{FileId, Span};

/// The methods of an array that call a function for each element.
const WALKS: [&str; 12] = [
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "reduce",
    "reduceRight",
    "some",
];

/// Those that put it in order.
const SORTS: [&str; 2] = ["sort", "toSorted"];

/// The marks of `program`, which is `text`.
pub(crate) fn read(program: &Program<'_>, text: &str, file: FileId) -> Vec<ParallelMark> {
    let Some(marks) = ParallelMarks::of(file, text) else {
        return Vec::new();
    };
    let mut reader = Marked { file, marks };
    reader.visit_program(program);
    let comments = program.comments.iter();
    reader
        .marks
        .finish(comments.map(|comment| (comment.span.start, comment.span.end)))
}

/// Finds what a mark stands above.
struct Marked<'text> {
    /// The file.
    file: FileId,
    /// What was found.
    marks: ParallelMarks<'text>,
}

impl<'a> Visit<'a> for Marked<'_> {
    fn visit_statement(&mut self, statement: &Statement<'a>) {
        let file = self.file;
        self.marks.visit(statement.span().start, || {
            let mut loops = Loops {
                file,
                found: Vec::new(),
            };
            loops.visit_statement(statement);
            loops.found
        });
        walk::walk_statement(self, statement);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        let file = self.file;
        self.marks.visit(method.span.start, || {
            let mut loops = Loops {
                file,
                found: Vec::new(),
            };
            loops.visit_method_definition(method);
            loops.found
        });
        walk::walk_method_definition(self, method);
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
    /// Adds the loop whose word is at `at` and whose turns run `body`.
    fn add(&mut self, at: Written, body: Written, is_sort: bool) {
        let span = |own: Written| Span::new(self.file, own.start, own.end);
        self.found.push(MarkedLoop {
            at: span(at),
            body: span(body),
            is_sort,
        });
    }
}

impl<'a> Visit<'a> for Loops {
    fn visit_statement(&mut self, statement: &Statement<'a>) {
        let body = match statement {
            Statement::ForStatement(own) => &own.body,
            Statement::ForOfStatement(own) => &own.body,
            Statement::ForInStatement(own) => &own.body,
            Statement::WhileStatement(own) => &own.body,
            Statement::DoWhileStatement(own) => &own.body,
            _ => return walk::walk_statement(self, statement),
        };
        self.add(statement.span(), body.span(), false);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return walk::walk_call_expression(self, call);
        };
        let name = member.property.name.as_str();
        let is_sort = SORTS.contains(&name);
        let (Some(first), Some(last)) = (call.arguments.first(), call.arguments.last()) else {
            if is_sort {
                self.add(member.property.span, call.span, true);
            }
            return walk::walk_call_expression(self, call);
        };
        if !is_sort && !WALKS.contains(&name) {
            return walk::walk_call_expression(self, call);
        }
        // What the list is made by is no part of the turns.
        self.visit_expression(&member.object);
        let arguments = Written::new(first.span().start, last.span().end);
        self.add(member.property.span, arguments, is_sort);
    }
}
