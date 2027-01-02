//! Which parameters without a type are worth a body at the types of each call.
//!
//! ```ts
//! function orderBy<T>(rows: T[], criteria: (keyof T | ((row: T) => unknown))[]): T[]
//! function compare(a: any, b: any): number { return a < b ? -1 : a > b ? 1 : 0; }
//! ```
//!
//! In the one body of `compare` both values are erased, and each `<` asks at run time what
//! they are. A body for two numbers does not. So a parameter whose type holds `unknown` or
//! `any` takes the type of the argument (`overload_at_call`), where the body does
//! something with the value that the type makes cheaper:
//!
//! - reads a property or an item of it, or reads another value by it as the key;
//! - calls it, or goes through it with `for…of`;
//! - orders it: `<`, `<=`, `>`, `>=`.
//!
//! A value that is only tested (`typeof value === "string"`) or handed on gains nothing that
//! pays for a body, and every program has many such functions. A name counts wherever it
//! stands, so one that an inner function declares again counts for the outer one too: that
//! asks for a body too many, and never changes what a program does.

use std::collections::HashSet;

use oxc::ast::ast::{
    BinaryExpression, BindingPattern, CallExpression, ComputedMemberExpression, Expression,
    ForOfStatement, Function, StaticMemberExpression,
};
use oxc::ast_visit::{Visit, walk};

use crate::lowering::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// The positions of the parameters of `function`, lowered as `lowered`, that take the
    /// type of the argument in a body made for a call.
    pub(super) fn params_read_untyped(
        &self,
        function: &Function<'_>,
        lowered: &smelt_hir::Function,
    ) -> Vec<usize> {
        let Some(body) = &function.body else {
            return Vec::new();
        };
        let untyped: Vec<(usize, &str)> = (function.params.items.iter())
            .zip(&lowered.params)
            .enumerate()
            .filter(|(_, (_, param))| self.type_mentions_unknown(param.ty))
            .filter_map(|(index, (written, _))| {
                let BindingPattern::BindingIdentifier(name) = &written.pattern else {
                    return None;
                };
                Some((index, name.name.as_str()))
            })
            .collect();
        if untyped.is_empty() {
            return Vec::new();
        }
        let mut read = ReadNames::default();
        read.visit_function_body(body);
        let names = untyped.into_iter();
        names
            .filter(|(_, name)| read.names.contains(*name))
            .map(|(index, _)| index)
            .collect()
    }
}

/// The names of the values that a body reads in a way their type makes cheaper.
#[derive(Default)]
struct ReadNames {
    /// The names found so far.
    names: HashSet<String>,
}

impl ReadNames {
    /// Adds `value` if it is a name.
    fn add(&mut self, value: &Expression<'_>) {
        if let Expression::Identifier(name) = value.get_inner_expression() {
            self.names.insert(name.name.to_string());
        }
    }
}

impl<'a> Visit<'a> for ReadNames {
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.add(&member.object);
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        self.add(&member.object);
        self.add(&member.expression);
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.add(&call.callee);
        walk::walk_call_expression(self, call);
    }

    fn visit_for_of_statement(&mut self, each: &ForOfStatement<'a>) {
        self.add(&each.right);
        walk::walk_for_of_statement(self, each);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if binary.operator.is_compare() {
            self.add(&binary.left);
            self.add(&binary.right);
        }
        walk::walk_binary_expression(self, binary);
    }
}
