//! Declarations written without a type, given the `any` TypeScript gives them.
//!
//! Where a project turns `noImplicitAny` off, a parameter of a function may have
//! no type, and it is `any` then. So is a member of an interface, and what a
//! signature without one returns. The type is written where it is missing, and
//! lowering reads a declaration in one way.
//!
//! Only the declarations no context types are here: what a function expression
//! is given to may say its parameters, and the initializer or the constructor
//! may say a class field, so for those lowering asks the type checker.

#![expect(
    clippy::redundant_pub_crate,
    reason = "normalizing a module calls it; `pub` here would be an unreachable_pub"
)]

use std::collections::HashSet;

use oxc::allocator::{Allocator, Box as ArenaBox};
use oxc::ast::StaticPropertyName;
use oxc::ast::ast::{
    ClassBody, ClassElement, FormalParameters, Function, FunctionType, MethodDefinition,
    MethodDefinitionKind, Program, TSCallSignatureDeclaration, TSConstructSignatureDeclaration,
    TSConstructorType, TSFunctionType, TSMethodSignature, TSMethodSignatureKind,
    TSPropertySignature, TSType, TSTypeAnnotation,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::span::{GetSpan, Span};
use oxc::syntax::scope::ScopeFlags;

/// Write `any` for each type that a declaration of `program` leaves out and
/// nothing else says.
pub(crate) fn write_any<'a>(program: &mut Program<'a>, allocator: &'a Allocator) {
    WriteAny {
        builder: AstBuilder::new(allocator),
        read: Vec::new(),
    }
    .visit_program(program);
}

/// Writes the missing types.
struct WriteAny<'a> {
    /// Makes the nodes.
    builder: AstBuilder<'a>,
    /// For each class around, the accessors a `get` types: its keys, with
    /// whether they are static.
    read: Vec<HashSet<(String, bool)>>,
}

impl<'a> WriteAny<'a> {
    /// An annotation `any` for the declaration that ends at `after`.
    fn any(&self, after: Span) -> ArenaBox<'a, TSTypeAnnotation<'a>> {
        let place = Span::empty(after.end);
        let ty = TSType::new_ts_any_keyword(place, &self.builder);
        TSTypeAnnotation::boxed(place, ty, &self.builder)
    }

    /// Give each of `params` that has no type and no default `any`, and a rest
    /// a list of it.
    fn parameters(&self, params: &mut FormalParameters<'a>) {
        for param in &mut params.items {
            if param.type_annotation.is_none() && param.initializer.is_none() {
                param.type_annotation = Some(self.any(param.pattern.span()));
            }
        }
        if let Some(rest) = &mut params.rest
            && rest.type_annotation.is_none()
        {
            let place = Span::empty(rest.span.end);
            let item = TSType::new_ts_any_keyword(place, &self.builder);
            let list = TSType::new_ts_array_type(place, item, &self.builder);
            rest.type_annotation = Some(TSTypeAnnotation::boxed(place, list, &self.builder));
        }
    }

    /// [`Self::parameters`] of a signature, and what it returns.
    fn signature(
        &self,
        params: &mut FormalParameters<'a>,
        returned: &mut Option<ArenaBox<'a, TSTypeAnnotation<'a>>>,
    ) {
        self.parameters(params);
        if returned.is_none() {
            *returned = Some(self.any(params.span));
        }
    }
}

impl<'a> VisitMut<'a> for WriteAny<'a> {
    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        match function.r#type {
            FunctionType::FunctionDeclaration => self.parameters(&mut function.params),
            FunctionType::TSDeclareFunction => {
                self.signature(&mut function.params, &mut function.return_type);
            }
            FunctionType::FunctionExpression | FunctionType::TSEmptyBodyFunctionExpression => {}
        }
        walk_mut::walk_function(self, function, flags);
    }

    fn visit_class_body(&mut self, body: &mut ClassBody<'a>) {
        let read = body.body.iter().filter_map(|element| match element {
            ClassElement::MethodDefinition(method) if method.kind == MethodDefinitionKind::Get => {
                let name = method.key.static_name()?.into_cow_str()?;
                Some((name.into_owned(), method.r#static))
            }
            _ => None,
        });
        self.read.push(read.collect());
        walk_mut::walk_class_body(self, body);
        self.read.pop();
    }

    fn visit_method_definition(&mut self, method: &mut MethodDefinition<'a>) {
        let typed_by_getter = method.kind == MethodDefinitionKind::Set
            && method
                .key
                .static_name()
                .and_then(StaticPropertyName::into_cow_str)
                .is_some_and(|name| {
                    let key = (name.into_owned(), method.r#static);
                    self.read.last().is_some_and(|read| read.contains(&key))
                });
        let function = &mut *method.value;
        if function.body.is_none() && method.kind == MethodDefinitionKind::Method {
            self.signature(&mut function.params, &mut function.return_type);
        } else if !typed_by_getter {
            self.parameters(&mut function.params);
        }
        walk_mut::walk_method_definition(self, method);
    }

    fn visit_ts_property_signature(&mut self, property: &mut TSPropertySignature<'a>) {
        if property.type_annotation.is_none() {
            property.type_annotation = Some(self.any(property.key.span()));
        }
        walk_mut::walk_ts_property_signature(self, property);
    }

    fn visit_ts_method_signature(&mut self, method: &mut TSMethodSignature<'a>) {
        if method.kind == TSMethodSignatureKind::Method {
            self.signature(&mut method.params, &mut method.return_type);
        }
        walk_mut::walk_ts_method_signature(self, method);
    }

    fn visit_ts_call_signature_declaration(
        &mut self,
        signature: &mut TSCallSignatureDeclaration<'a>,
    ) {
        self.signature(&mut signature.params, &mut signature.return_type);
        walk_mut::walk_ts_call_signature_declaration(self, signature);
    }

    fn visit_ts_construct_signature_declaration(
        &mut self,
        signature: &mut TSConstructSignatureDeclaration<'a>,
    ) {
        self.signature(&mut signature.params, &mut signature.return_type);
        walk_mut::walk_ts_construct_signature_declaration(self, signature);
    }

    fn visit_ts_function_type(&mut self, function: &mut TSFunctionType<'a>) {
        self.parameters(&mut function.params);
        walk_mut::walk_ts_function_type(self, function);
    }

    fn visit_ts_constructor_type(&mut self, constructor: &mut TSConstructorType<'a>) {
        self.parameters(&mut constructor.params);
        walk_mut::walk_ts_constructor_type(self, constructor);
    }
}
