//! Which code of a file is strict, where a refused `delete` is a `TypeError`
//! and not `false`.
//!
//! A file with an `import` or an `export` is a module, all of it strict. Any
//! other file is a script, as Node runs it: strict are its class bodies and what
//! a `"use strict"` directive begins
//! (<https://tc39.es/ecma262/#sec-strict-mode-code>).

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing a module calls it; `pub` here would be an unreachable_pub"
)]

use std::path::Path;

use oxc::ast::ast::{ArrowFunctionExpression, Class, Function};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::ParserReturn;
use oxc::span::Span;
use oxc::syntax::scope::ScopeFlags;

/// The strict code of a file.
#[derive(Debug, Clone, Default)]
pub(crate) struct StrictCode(Vec<Span>);

impl StrictCode {
    /// The strict code of the file at `path`, as it was parsed.
    pub(crate) fn of(parsed: &ParserReturn<'_>, path: &str) -> Self {
        let program = &parsed.program;
        if parsed.module_record.has_module_syntax
            || Path::new(path)
                .extension()
                .is_some_and(|extension| extension == "mts")
            || program.has_use_strict_directive()
        {
            return Self(Vec::from([program.span]));
        }
        let mut strict = Self::default();
        strict.visit_program(program);
        strict
    }

    /// Whether the code at `span` is strict.
    pub(crate) fn holds(&self, span: Span) -> bool {
        self.0.iter().any(|strict| strict.contains_inclusive(span))
    }
}

impl<'a> Visit<'a> for StrictCode {
    fn visit_class(&mut self, class: &Class<'a>) {
        self.0.push(class.span);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function
            .body
            .as_ref()
            .is_some_and(|body| body.has_use_strict_directive())
        {
            self.0.push(function.span);
        } else {
            walk::walk_function(self, function, flags);
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if arrow.body.has_use_strict_directive() {
            self.0.push(arrow.span);
        } else {
            walk::walk_arrow_function_expression(self, arrow);
        }
    }
}
