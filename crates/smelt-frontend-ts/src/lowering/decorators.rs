//! Method decorators, called where the class is evaluated.
//!
//! A decorator is a function: it gets the method and says what stands in its
//! place. So the class
//!
//! ```ts
//! class Counter { @times(3) run(step: number): number { return step; } }
//! ```
//!
//! is written, before it is lowered, as the class that calls it:
//!
//! ```ts
//! class Counter {
//!   static #decorator_0 = times(3);
//!   static #decorated_run = Counter.#decorator_0(
//!     function run(this: Counter, step: number): number { return this.#undecorated_run(step); },
//!     { kind: "method", name: "run", .. });
//!   run(step: number): number { return Counter.#decorated_run.call(this, step); }
//!   #undecorated_run(step: number): number { return step; }
//! }
//! ```
//!
//! What the decorator does then happens in the program, in the order ECMA-262
//! gives (`ClassDefinitionEvaluation`): the decorator expressions as they stand,
//! then their calls, those of static methods first and of one method from the
//! last to the first, then the static fields and blocks. A decorator the
//! checker says returns nothing needs no slot: the method stays a direct call.
//!
//! The slot has the method's own type
//! ([`ModuleBuilder::decorated_slot_types`]), so a call through it is typed
//! whatever types the decorator declares.
//!
//! The added nodes stand after the end of the file, where the checker says
//! nothing, except the decorator's call: it takes the place of the decorator
//! (`@times(3)`), which is where the checker says what it resolved to.

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn, TakeIn, Vec as ArenaVec};
use oxc::ast::ast::{
    BindingPattern, CallExpression, Class, ClassElement, Expression, FormalParameters,
    MethodDefinition, PrivateIdentifier, Program, PropertyDefinition, PropertyKey, Statement,
    TSTypeAnnotation,
};
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::parser::Parser;
use oxc::span::{GetSpan, SourceType, Span};
use oxc::syntax::keyword::is_reserved_keyword;
use smelt_hir::{ErasureReason, Type, TypeId};
use smelt_ts_model::{TsTypeFacts, TsTypeKind};
use std::collections::HashMap;
use std::fmt::Write as _;

use super::{ModuleBuilder, SmeltError};
use crate::context::AddInitializer;

/// What the name of a method's own body starts with.
const UNDECORATED: &str = "undecorated_";
/// What the name of the slot holding a decorated method starts with.
const DECORATED: &str = "decorated_";

/// Write the decorated classes of `program`, the module `source` at `path`, as
/// classes that call their decorators ([module docs](self)). `initializers`
/// says whether the program names `addInitializer`.
pub(in crate::lowering) fn call_decorators<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    (source, path): (&str, &str),
    facts: Option<&TsTypeFacts>,
    initializers: AddInitializer,
) {
    if !source.contains('@') {
        return;
    }
    DecoratedClasses {
        allocator,
        path,
        facts,
        initializers,
        free: u32::try_from(source.len()).unwrap_or(u32::MAX),
    }
    .visit_program(program);
}

/// The visitor behind [`call_decorators`].
struct DecoratedClasses<'s, 'a> {
    /// The module's arena.
    allocator: &'a Allocator,
    /// The module's path.
    path: &'s str,
    /// What the checker says of the program.
    facts: Option<&'s TsTypeFacts>,
    /// Whether a decorator can add an initializer.
    initializers: AddInitializer,
    /// The first place after the file no added node stands at.
    free: u32,
}

/// What a decorator can return.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Returned {
    /// Nothing.
    Nothing,
    /// A function.
    Function,
    /// Either, as far as its type says.
    Either,
}

/// The nodes of the class that stand in what is written about it as text, by
/// the name each has there.
#[derive(Default)]
struct Holes<'a> {
    /// Expressions (`$e0`).
    expressions: Vec<Expression<'a>>,
    /// Parameter lists (`$p0`).
    parameters: Vec<FormalParameters<'a>>,
    /// Return types (`$r0`).
    returns: Vec<ArenaBox<'a, TSTypeAnnotation<'a>>>,
    /// The place of each expression kept in `#decorator_N`.
    kept: Vec<Span>,
    /// The places of the decorators whose calls are written `$cN(..)`.
    calls: Vec<Span>,
}

/// The text of what a class gets, and the nodes in it.
struct Written<'a> {
    /// The static members, in the order they run.
    statics: String,
    /// Members that take the place of the decorated ones, by position.
    replaced: Vec<usize>,
    /// Their text.
    members: String,
    /// The nodes of the class in both.
    holes: Holes<'a>,
}

impl<'a> VisitMut<'a> for DecoratedClasses<'_, 'a> {
    fn visit_class(&mut self, class: &mut Class<'a>) {
        walk_mut::walk_class(self, class);
        if smelt_specialize::calls_decorators_in_place(class)
            && let Some(name) = class.id.as_ref().map(|id| id.name.to_string())
        {
            self.rewrite(class, &name);
        }
    }
}

impl<'a> DecoratedClasses<'_, 'a> {
    /// Write the class `name` as one that calls its decorators.
    fn rewrite(&mut self, class: &mut Class<'a>, name: &str) {
        let arguments = class.type_parameters.as_ref().map_or_default(|declared| {
            format!("<{}>", vec!["any"; declared.params.len()].join(", "))
        });
        let instance = format!("{name}{arguments}");
        let mut written = Written {
            statics: String::new(),
            replaced: Vec::new(),
            members: String::new(),
            holes: Holes::default(),
        };
        let has_static = Self::decorated(class).any(|(_, method)| method.r#static);
        let has_instance = Self::decorated(class).any(|(_, method)| !method.r#static);
        if self.initializers == AddInitializer::Named {
            for (declared, owner, list) in [
                (has_static, format!("typeof {name}"), "class_initializers"),
                (has_instance, instance.clone(), "initializers"),
            ] {
                if declared {
                    let _ = write!(
                        written.statics,
                        "static #{list}: ((this: {owner}) => void)[] = [];"
                    );
                }
            }
        }
        let callees = self.decorator_values(class, name, &mut written);
        for want_static in [true, false] {
            for (position, method) in Self::decorated(class) {
                if method.r#static == want_static {
                    let owner = if want_static {
                        "any".to_owned()
                    } else {
                        instance.clone()
                    };
                    let own = callees.get(&position).map_or(&[][..], Vec::as_slice);
                    self.decorate(method, (name, &owner), own, &mut written);
                    written.replaced.push(position);
                }
            }
        }
        if self.initializers == AddInitializer::Named && has_static {
            let _ = write!(
                written.statics,
                "static {{ for (const run of {name}.#class_initializers) run.call({name}); }}"
            );
        }
        let made = if self.initializers == AddInitializer::Named && has_instance {
            let _ = write!(
                written.members,
                "static #initialize(made: {instance}): void \
                 {{ for (const run of {name}.#initializers) run.call(made); }}"
            );
            format!("#initialized: void = {name}.#initialize(this as any);")
        } else {
            String::new()
        };
        self.splice(class, written, &made);
    }

    /// The decorated methods of `class`, by position in its body.
    fn decorated<'c>(
        class: &'c Class<'a>,
    ) -> impl Iterator<Item = (usize, &'c MethodDefinition<'a>)> {
        class
            .body
            .body
            .iter()
            .enumerate()
            .filter_map(|(position, element)| match element {
                ClassElement::MethodDefinition(method) if !method.decorators.is_empty() => {
                    Some((position, &**method))
                }
                _ => None,
            })
    }

    /// What each decorator of `class` is called by. One that is no name is
    /// evaluated, and kept in a static of its own, before any is called.
    fn decorator_values(
        &self,
        class: &Class<'a>,
        name: &str,
        written: &mut Written<'a>,
    ) -> HashMap<usize, Vec<String>> {
        Self::decorated(class)
            .map(|(position, method)| {
                let callees = method
                    .decorators
                    .iter()
                    .map(|decorator| {
                        let hole = written.holes.expressions.len();
                        written
                            .holes
                            .expressions
                            .push(decorator.expression.clone_in(self.allocator));
                        if matches!(decorator.expression, Expression::Identifier(_)) {
                            return format!("$e{hole}");
                        }
                        let value = written.holes.kept.len();
                        written.holes.kept.push(decorator.expression.span());
                        let _ = write!(written.statics, "static #decorator_{value} = $e{hole};");
                        format!("{name}.#decorator_{value}")
                    })
                    .collect();
                (position, callees)
            })
            .collect()
    }

    /// Write the calls of the decorators of `method`, which `callees` name, and
    /// the method that takes its place in the class `name`, whose instances
    /// have the type `owner`.
    fn decorate(
        &self,
        method: &MethodDefinition<'a>,
        (name, owner): (&str, &str),
        callees: &[String],
        written: &mut Written<'a>,
    ) {
        let key = MethodKey::of(method, written.holes.expressions.len());
        if let Some(computed) = key.computed(method) {
            written
                .holes
                .expressions
                .push(computed.clone_in(self.allocator));
        }
        let (parameters, passed) = self.forwarded(&method.value.params, name);
        let hole = written.holes.parameters.len();
        written.holes.parameters.push(parameters);
        let returned = method
            .value
            .return_type
            .as_ref()
            .map_or_default(|annotation| {
                let returned = written.holes.returns.len();
                written
                    .holes
                    .returns
                    .push(annotation.clone_in(self.allocator));
                format!(": $r{returned}")
            });
        let plain = &key.plain;
        let holder = if method.r#static { name } else { "this" };
        // A method can be named `delete`, a function expression cannot.
        let own_name = if is_name(plain) && !is_reserved_keyword(plain) {
            plain.as_str()
        } else {
            ""
        };
        let mut value = format!(
            "function {own_name}(this: {owner}, $p{hole}){returned} \
             {{ return {holder}.#{UNDECORATED}{plain}({passed}); }}"
        );
        let mut kept = 0_usize;
        let mut replaced = false;
        for (decorator, callee) in method.decorators.iter().zip(callees).rev() {
            let call = written.holes.calls.len();
            written.holes.calls.push(decorator.span);
            let context = self.context(&key, method.r#static, (name, owner));
            let answer = self.returned(decorator.span);
            if answer != Returned::Function && !value.starts_with(name) {
                let _ = write!(
                    written.statics,
                    "static #{DECORATED}{plain}_{kept} = {value};"
                );
                value = format!("{name}.#{DECORATED}{plain}_{kept}");
                kept = kept.saturating_add(1);
            }
            let called = format!("$c{call}({callee}, {value}, {context})");
            match answer {
                Returned::Nothing => {
                    let _ = write!(written.statics, "static {{ {called}; }}");
                }
                Returned::Function => value = called,
                Returned::Either => value = format!("({called} ?? {value})"),
            }
            replaced |= answer != Returned::Nothing;
        }
        let forwarded = if replaced {
            let _ = write!(written.statics, "static #{DECORATED}{plain} = {value};");
            let passed = if passed.is_empty() {
                "this".to_owned()
            } else {
                format!("this, {passed}")
            };
            format!("{name}.#{DECORATED}{plain}.call({passed})")
        } else {
            format!("{holder}.#{UNDECORATED}{plain}({passed})")
        };
        let place = if method.r#static { "static " } else { "" };
        let _ = write!(
            written.members,
            "{place}{}($p{hole}){returned} {{ return {forwarded}; }}",
            key.declared
        );
    }

    /// The context object a decorator of the method `key` gets.
    fn context(&self, key: &MethodKey, is_static: bool, (name, owner): (&str, &str)) -> String {
        let MethodKey {
            name: shown,
            read,
            private,
            ..
        } = key;
        let has = key.tested();
        let list = if is_static {
            "class_initializers"
        } else {
            "initializers"
        };
        let added = if self.initializers == AddInitializer::Named {
            format!("{name}.#{list}.push(added);")
        } else {
            String::new()
        };
        format!(
            "{{ kind: \"method\", name: {shown}, static: {is_static}, private: {private}, \
             access: {{ has: (of: {owner}) => {has} in of, get: (of: {owner}) => of{read} }}, \
             metadata: undefined as any, \
             addInitializer(added) {{ {added} }} }}"
        )
    }

    /// What the decorator at `span` returns.
    fn returned(&self, span: Span) -> Returned {
        match self
            .facts
            .and_then(|facts| facts.type_at(self.path, span.start, span.end))
            .map(|ty| &ty.kind)
        {
            Some(TsTypeKind::Void | TsTypeKind::Undefined | TsTypeKind::Never) => Returned::Nothing,
            Some(TsTypeKind::Object(object)) if !object.call_signatures.is_empty() => {
                Returned::Function
            }
            _ => Returned::Either,
        }
    }

    /// The parameters of a function that hands `parameters` on, and the
    /// arguments it passes. `taken` is a name none of them may have.
    ///
    /// A default stays with the method: the decorator's function sees the
    /// argument that is missing.
    fn forwarded(
        &self,
        parameters: &FormalParameters<'a>,
        taken: &str,
    ) -> (FormalParameters<'a>, String) {
        let mut handed = parameters.clone_in(self.allocator);
        let mut passed = Vec::new();
        for (position, parameter) in handed.items.iter_mut().enumerate() {
            let name = self.named(&mut parameter.pattern, position, taken);
            parameter.accessibility = None;
            if parameter.initializer.take().is_some() {
                parameter.optional = true;
            }
            passed.push(name);
        }
        if let Some(rest) = &mut handed.rest {
            let name = self.named(&mut rest.rest.argument, handed.items.len(), taken);
            passed.push(format!("...{name}"));
        }
        (handed, passed.join(", "))
    }

    /// The name `pattern` binds, once it binds one.
    fn named(&self, pattern: &mut BindingPattern<'a>, position: usize, taken: &str) -> String {
        if let BindingPattern::BindingIdentifier(id) = &*pattern
            && id.name != taken
        {
            return id.name.to_string();
        }
        let name = format!("argument_{position}");
        let builder = oxc::ast::builder::AstBuilder::new(self.allocator);
        *pattern = BindingPattern::BindingIdentifier(ArenaBox::new_in(
            oxc::ast::ast::BindingIdentifier::new(
                pattern.span(),
                self.allocator.alloc_str(&name),
                &builder,
            ),
            &self.allocator,
        ));
        name
    }

    /// Put what is `written` into `class`: the statics first, then `made`, and
    /// each decorated method renamed beside the one that takes its place.
    fn splice(&mut self, class: &mut Class<'a>, written: Written<'a>, made: &str) {
        let text = format!(
            "class Written {{ {}{made}{} }}",
            written.statics, written.members
        );
        let kept = self.allocator.alloc_str(&text);
        let parsed = Parser::new(
            self.allocator,
            kept,
            SourceType::default().with_typescript(true),
        )
        .parse();
        debug_assert!(
            parsed.diagnostics.is_empty(),
            "{:?} in {text}",
            parsed.diagnostics
        );
        let mut program = parsed.program;
        let Some(Statement::ClassDeclaration(parsed_class)) = program.body.first_mut() else {
            return;
        };
        let mut placed = Placed {
            allocator: self.allocator,
            after: self.free,
            class: class.span.start,
            holes: written.holes,
        };
        placed.visit_class(parsed_class);
        self.free = self
            .free
            .saturating_add(u32::try_from(text.len()).unwrap_or(u32::MAX));
        let own = class.body.body.take_in(&self.allocator);
        let mut body = ArenaVec::new_in(&self.allocator);
        let added = parsed_class.body.body.take_in(&self.allocator);
        let first_member = added.len().saturating_sub(
            written
                .replaced
                .len()
                .saturating_add(usize::from(!made.is_empty())),
        );
        let mut members = Vec::new();
        for (position, element) in added.into_iter().enumerate() {
            if position < first_member {
                body.push(element);
            } else {
                members.push(Some(element));
            }
        }
        for (position, mut element) in own.into_iter().enumerate() {
            let place = written
                .replaced
                .iter()
                .position(|replaced| *replaced == position);
            if let Some(place) = place
                && let ClassElement::MethodDefinition(method) = &mut element
            {
                if let Some(ClassElement::MethodDefinition(mut standing)) =
                    members.get_mut(place).and_then(Option::take)
                {
                    standing.accessibility = method.accessibility;
                    standing.r#override = method.r#override;
                    body.push(ClassElement::MethodDefinition(standing));
                }
                self.undecorate(method, class.span.start);
            }
            body.push(element);
        }
        body.extend(members.into_iter().flatten());
        class.body.body = body;
    }

    /// Make `method`, of the class at `start`, the private one its decorators
    /// are handed.
    fn undecorate(&self, method: &mut MethodDefinition<'a>, start: u32) {
        let plain = MethodKey::of(method, 0).plain;
        method.decorators = ArenaVec::new_in(&self.allocator);
        method.accessibility = None;
        method.r#override = false;
        method.computed = false;
        let builder = oxc::ast::builder::AstBuilder::new(self.allocator);
        let name = self
            .allocator
            .alloc_str(&of_class(&format!("{UNDECORATED}{plain}"), start));
        method.key = PropertyKey::PrivateIdentifier(ArenaBox::new_in(
            PrivateIdentifier::new(method.key.span(), name, &builder),
            &self.allocator,
        ));
    }
}

/// The private name `name` of the class at `start`, which no class that extends
/// it or that it extends has.
fn of_class(name: &str, start: u32) -> String {
    smelt_hir::shared_private_name(name, usize::try_from(start).unwrap_or_default())
}

/// How a decorated method is named.
struct MethodKey {
    /// The name in letters a private name may have.
    plain: String,
    /// The key as the class declares it.
    declared: String,
    /// The name the context gives, as an expression.
    name: String,
    /// The member read of it.
    read: String,
    /// Whether it is a private name.
    private: bool,
}

impl MethodKey {
    /// The key of `method`; a computed one is the expression `$e` and `hole`.
    fn of(method: &MethodDefinition<'_>, hole: usize) -> Self {
        if let PropertyKey::PrivateIdentifier(id) = &method.key {
            let spelled = format!("#{}", id.name);
            return Self {
                plain: id.name.to_string(),
                name: format!("\"{spelled}\""),
                read: format!(".{spelled}"),
                declared: spelled,
                private: true,
            };
        }
        match method
            .key
            .static_name()
            .and_then(oxc::ast::StaticPropertyName::into_cow_str)
        {
            Some(name) if is_name(&name) => Self {
                plain: name.to_string(),
                name: format!("\"{name}\""),
                read: format!(".{name}"),
                declared: name.into_owned(),
                private: false,
            },
            _ => Self {
                plain: format!("at_{}", method.span.start),
                name: format!("$e{hole}"),
                read: format!("[$e{hole}]"),
                declared: format!("[$e{hole}]"),
                private: false,
            },
        }
    }

    /// The expression of `method`'s key, when the key is not a name.
    fn computed<'m, 'a>(&self, method: &'m MethodDefinition<'a>) -> Option<&'m Expression<'a>> {
        self.declared
            .starts_with('[')
            .then(|| method.key.as_expression())
            .flatten()
    }

    /// What `in` tests for the member with.
    fn tested(&self) -> &str {
        if self.private {
            &self.declared
        } else {
            &self.name
        }
    }
}

/// Whether `text` can be written as a name.
fn is_name(text: &str) -> bool {
    let mut letters = text.chars();
    letters
        .next()
        .is_some_and(|first| first == '_' || first == '$' || first.is_alphabetic())
        && letters.all(|letter| letter == '_' || letter == '$' || letter.is_alphanumeric())
}

/// Puts what was parsed from text at its place, with the class's own nodes in
/// it.
struct Placed<'a> {
    /// The module's arena.
    allocator: &'a Allocator,
    /// The place of the text.
    after: u32,
    /// The start of the class.
    class: u32,
    /// The class's nodes.
    holes: Holes<'a>,
}

impl Placed<'_> {
    /// The number of the hole `name` when it is one of `kind`.
    fn hole(name: &str, kind: &str) -> Option<usize> {
        name.strip_prefix(kind)?.parse().ok()
    }
}

impl<'a> VisitMut<'a> for Placed<'a> {
    fn visit_span(&mut self, span: &mut Span) {
        *span = Span::new(
            span.start.saturating_add(self.after),
            span.end.saturating_add(self.after),
        );
    }

    fn visit_private_identifier(&mut self, identifier: &mut PrivateIdentifier<'a>) {
        self.visit_span(&mut identifier.span);
        let name = identifier.name.as_str();
        // The method's own private name is as it was.
        if name.starts_with(UNDECORATED)
            || name.starts_with(DECORATED)
            || name.starts_with("decorator_")
            || matches!(
                name,
                "initializers" | "class_initializers" | "initialize" | "initialized"
            )
        {
            identifier.name = self.allocator.alloc_str(&of_class(name, self.class)).into();
        }
    }

    /// The checker says what type a kept decorator has where it is written.
    fn visit_property_definition(&mut self, property: &mut PropertyDefinition<'a>) {
        let kept = property
            .key
            .private_name()
            .and_then(|name| Self::hole(&name, "decorator_"))
            .and_then(|kept| self.holes.kept.get(kept))
            .copied();
        walk_mut::walk_property_definition(self, property);
        if let Some(span) = kept
            && let PropertyKey::PrivateIdentifier(id) = &mut property.key
        {
            id.span = span;
        }
    }

    fn visit_formal_parameters(&mut self, parameters: &mut FormalParameters<'a>) {
        walk_mut::walk_formal_parameters(self, parameters);
        let hole = parameters
            .items
            .first()
            .and_then(|parameter| parameter.pattern.get_identifier_name())
            .and_then(|name| Self::hole(&name, "$p"));
        if let Some(handed) = hole.and_then(|hole| self.holes.parameters.get(hole)) {
            *parameters = handed.clone_in(self.allocator);
        }
    }

    fn visit_ts_type_annotation(&mut self, annotation: &mut TSTypeAnnotation<'a>) {
        walk_mut::walk_ts_type_annotation(self, annotation);
        if let oxc::ast::ast::TSType::TSTypeReference(reference) = &annotation.type_annotation
            && let oxc::ast::ast::TSTypeName::IdentifierReference(id) = &reference.type_name
            && let Some(returned) =
                Self::hole(&id.name, "$r").and_then(|hole| self.holes.returns.get(hole))
        {
            annotation.type_annotation = returned.type_annotation.clone_in(self.allocator);
        }
    }

    fn visit_call_expression(&mut self, call: &mut CallExpression<'a>) {
        walk_mut::walk_call_expression(self, call);
        if let Expression::Identifier(id) = &call.callee
            && let Some(span) =
                Self::hole(&id.name, "$c").and_then(|hole| self.holes.calls.get(hole))
        {
            call.span = *span;
            let mut arguments = call.arguments.take_in(&self.allocator).into_iter();
            if let Some(callee) = arguments.next().map(Expression::try_from)
                && let Ok(callee) = callee
            {
                call.callee = callee;
            }
            call.arguments.extend(arguments);
        }
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        if let Expression::Identifier(id) = &*expression
            && let Some(own) =
                Self::hole(&id.name, "$e").and_then(|hole| self.holes.expressions.get(hole))
        {
            *expression = own.clone_in(self.allocator);
        }
    }
}

/// Whether [`call_decorators`] wrote `class`.
pub(in crate::lowering) fn calls_its_decorators(class: &Class<'_>) -> bool {
    class.body.body.iter().any(|element| {
        matches!(element, ClassElement::MethodDefinition(method) if undecorated(method).is_some())
    })
}

/// The name of the decorated method that `method` is the body of.
fn undecorated<'m>(method: &'m MethodDefinition<'_>) -> Option<&'m str> {
    let PropertyKey::PrivateIdentifier(id) = &method.key else {
        return None;
    };
    let name = id.name.as_str().strip_prefix(UNDECORATED)?;
    let plain = smelt_hir::declared_private_name(name);
    (plain != name).then_some(plain)
}

impl ModuleBuilder<'_> {
    /// The type of each slot `class` (of type `class_ty`) holds a decorated
    /// method in: the method's own.
    pub(in crate::lowering) fn decorated_slot_types(
        &mut self,
        class: &Class<'_>,
        class_ty: TypeId,
    ) -> Result<HashMap<String, TypeId>, SmeltError> {
        let mut slots = HashMap::new();
        // One slot is there for every `Box<T>`, so it holds a method of any.
        let own = match self.ctx.krate.types.get(class_ty) {
            Some(Type::Class { args, .. }) => args.clone(),
            _ => Vec::new(),
        };
        let mut any = HashMap::new();
        for argument in own {
            if let Some(&Type::TypeParam { name }) = self.ctx.krate.types.get(argument) {
                any.insert(name, self.erase(ErasureReason::ErasedGeneric));
            }
        }
        for element in &class.body.body {
            if let ClassElement::MethodDefinition(method) = element
                && let Some(plain) = undecorated(method)
            {
                let ty = self.method_signature_function_type(method)?;
                slots.insert(plain.to_owned(), self.substitute_type_params(ty, &any));
            }
        }
        Ok(slots)
    }

    /// The type of the slot `key` names, when it holds a decorated method of
    /// the class being lowered.
    pub(in crate::lowering) fn decorated_slot_type(&self, key: &PropertyKey<'_>) -> Option<TypeId> {
        let PropertyKey::PrivateIdentifier(id) = key else {
            return None;
        };
        let slot = smelt_hir::declared_private_name(id.name.strip_prefix(DECORATED)?);
        self.decorated_slots.get(slot).copied().or_else(|| {
            let (method, kept) = slot.rsplit_once('_')?;
            kept.bytes()
                .all(|digit| digit.is_ascii_digit())
                .then(|| self.decorated_slots.get(method).copied())
                .flatten()
        })
    }
}
