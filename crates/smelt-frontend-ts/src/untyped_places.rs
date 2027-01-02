//! Places where a package's code does not have the type its declarations say.
//!
//! ```js
//! const callbacks = text.callbacks; // `text: string`, says the package
//! ```
//!
//! The code is what runs, so the member is looked up on the value there is. The
//! place is written `(text as any).callbacks`: a read answers what the value holds,
//! a write stays on it and a call calls what is found.
//!
//! ```js
//! function width(box) { return box.width; } // `width(box: any): number`
//! ```
//!
//! A function that may give something else answers an untyped value. The checker still
//! types a call of it as declared, which makes the result a claim
//! (`crate::lowering::claimed_results`). A list is checked where it is returned
//! (`box.items as number[]`), so that what is none throws and what is one stays typed.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate's entry points call it; `pub` here would be an unreachable_pub"
)]

use std::collections::HashSet;

use oxc::allocator::{Allocator, CloneIn as _, TakeIn as _};
use oxc::ast::ast::{
    ArrowFunctionExpression, ComputedMemberExpression, Expression, Function, Program,
    ReturnStatement, StaticMemberExpression, TSType, TSTypeAnnotation,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::span::{GetSpan as _, SPAN, Span};
use oxc::syntax::scope::ScopeFlags;

/// Make the member of `program` that the checker misses at one of `places` a member of an
/// untyped value, the result it does not find there an untyped one, and the value returned
/// there as a list one that is checked.
pub(crate) fn read_untyped<'a>(
    program: &mut Program<'a>,
    places: &HashSet<(u32, u32)>,
    allocator: &'a Allocator,
) {
    UntypedPlaces {
        builder: AstBuilder::new(allocator),
        allocator,
        places,
        results: Vec::new(),
    }
    .visit_program(program);
}

/// The visitor of [`read_untyped`].
struct UntypedPlaces<'a, 's> {
    /// Makes the nodes.
    builder: AstBuilder<'a>,
    /// Holds the nodes.
    allocator: &'a Allocator,
    /// Where the checker misses a member (at its name, at its computed key, or at the
    /// whole access with one), a primitive result (at its type) or a list returned.
    places: &'s HashSet<(u32, u32)>,
    /// What each function around the visited node declares to give, awaited.
    results: Vec<Option<TSType<'a>>>,
}

impl<'a> UntypedPlaces<'a, '_> {
    /// Whether the checker misses the type at `span`.
    fn misses(&self, span: Span) -> bool {
        self.places.contains(&(span.start, span.end))
    }

    /// Write `object` as `(object as any)`.
    fn forget_type(&self, object: &mut Expression<'a>) {
        let value = object.take_in(&self.builder);
        let span = value.span();
        let any = TSType::new_ts_any_keyword(span, &self.builder);
        *object = Expression::new_ts_as_expression(span, value, any, &self.builder);
    }

    /// Enter a function that declares to give `result`, and make that untyped if it is not
    /// what the function gives.
    fn enter(&mut self, result: Option<&mut TSTypeAnnotation<'a>>) {
        let declared = result.map(|annotation| {
            let is_missed = self.misses(annotation.type_annotation.span());
            of_awaited(&mut annotation.type_annotation, |awaited| {
                let declared = awaited.clone_in(self.allocator);
                if is_missed {
                    // At no place of the source, whose type the checker would be asked for.
                    *awaited = TSType::new_ts_any_keyword(SPAN, &self.builder);
                }
                declared
            })
        });
        self.results.push(declared);
    }

    /// Check that `value`, which the innermost function returns, is what it declares.
    fn check(&self, value: &mut Expression<'a>) {
        let span = value.span();
        if self.misses(span)
            && let Some(Some(declared)) = self.results.last()
        {
            let declared = declared.clone_in(self.allocator);
            let returned = value.take_in(&self.builder);
            *value = Expression::new_ts_as_expression(span, returned, declared, &self.builder);
        }
    }
}

/// What `change` makes of the type in `ty` that awaiting a value of it gives.
fn of_awaited<'a, R>(ty: &mut TSType<'a>, change: impl FnOnce(&mut TSType<'a>) -> R) -> R {
    if let TSType::TSTypeReference(named) = &mut *ty
        && (named.type_name.get_identifier_reference()).is_some_and(|name| name.name == "Promise")
        && let Some(given) = named.type_arguments.as_mut()
        && let [awaited] = given.params.as_mut_slice()
    {
        return change(awaited);
    }
    change(ty)
}

impl<'a> VisitMut<'a> for UntypedPlaces<'a, '_> {
    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        self.enter(function.return_type.as_deref_mut());
        walk_mut::walk_function(self, function, flags);
        self.results.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        self.enter(arrow.return_type.as_deref_mut());
        if let Some(given) = arrow.body.as_expression_mut() {
            self.check(given);
        }
        walk_mut::walk_arrow_function_expression(self, arrow);
        self.results.pop();
    }

    fn visit_return_statement(&mut self, statement: &mut ReturnStatement<'a>) {
        if let Some(value) = &mut statement.argument {
            self.check(value);
        }
        walk_mut::walk_return_statement(self, statement);
    }

    fn visit_static_member_expression(&mut self, member: &mut StaticMemberExpression<'a>) {
        if self.misses(member.property.span) {
            self.forget_type(&mut member.object);
        }
        walk_mut::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &mut ComputedMemberExpression<'a>) {
        if self.misses(member.span) || self.misses(member.expression.span()) {
            self.forget_type(&mut member.object);
        }
        walk_mut::walk_computed_member_expression(self, member);
    }
}
