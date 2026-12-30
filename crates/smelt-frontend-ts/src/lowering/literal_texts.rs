//! Notes which declarations of a module state a union of string literals
//! ([`smelt_hir::literal_texts`]).
//!
//! The checker evaluates each annotation, so an alias, an imported type, `keyof`
//! and a mapped type are noted as the union they are. A declaration without an
//! annotation states nothing: `const unit = "day"` is a string that starts as
//! one text.

use oxc::ast::ast::{
    ArrowFunctionExpression, BindingPattern, FormalParameter, FormalParameters, Function,
    MethodDefinition, MethodDefinitionKind, MethodDefinitionType, Program, PropertyDefinition,
    TSMethodSignature, TSPropertySignature, TSTypeAnnotation, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::{GetSpan, Span};
use smelt_hir::literal_texts::{LiteralTexts, TextUnion};
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// Notes the literal unions the declarations of `program` state.
    pub(in crate::lowering) fn note_literal_texts(&mut self, program: &Program<'_>) {
        let Some(facts) = self.ts_facts else {
            return;
        };
        let mut declared = Declared::default();
        declared.visit_program(program);
        let stated = |annotation: Span| {
            facts
                .type_node_id_at(&self.path, annotation.start, annotation.end)
                .map(|ty| literal_texts(facts, ty, &mut Vec::new()))
                .unwrap_or_default()
        };
        let values = declared
            .found
            .iter()
            .map(|(declaration, annotation)| (*declaration, stated(*annotation)));
        let methods = declared.methods.iter().map(|(declaration, parts)| {
            let parts = parts
                .iter()
                .map(|part| part.map(stated).unwrap_or_default());
            (*declaration, LiteralTexts::around(parts))
        });
        let noted: Vec<_> = values
            .chain(methods)
            .filter(|(_, texts)| !texts.is_empty())
            .map(|(declaration, texts)| (self.span(declaration.start, declaration.end), texts))
            .collect();
        self.ctx.krate.literal_texts.extend(noted);
    }
}

/// The annotated declarations of a module: the span HIR gives what each
/// declares, and its annotation's.
#[derive(Default)]
struct Declared {
    /// Those found so far.
    found: Vec<(Span, Span)>,
    /// The methods without a body, of interfaces and abstract classes, each with the
    /// annotations of its parameters and its result: the parts of a function type.
    methods: Vec<(Span, Vec<Option<Span>>)>,
}

impl Declared {
    /// Adds the declaration at `span`, if it has an annotation.
    fn add(&mut self, span: Span, annotation: Option<&TSTypeAnnotation<'_>>) {
        let written = annotation.map(|written| (span, written.type_annotation.span()));
        self.found.extend(written);
    }

    /// Adds the method at `span`, which has no body.
    fn add_signature(
        &mut self,
        span: Span,
        params: &FormalParameters<'_>,
        gives: Option<&TSTypeAnnotation<'_>>,
    ) {
        let written = |annotation: Option<&TSTypeAnnotation<'_>>| {
            annotation.map(|written| written.type_annotation.span())
        };
        let parameters = params.items.iter();
        let rest = params.rest.iter();
        let parts = parameters
            .map(|parameter| written(parameter.type_annotation.as_deref()))
            .chain(rest.map(|parameter| written(parameter.type_annotation.as_deref())))
            .chain([written(gives)]);
        self.methods.push((span, parts.collect()));
    }

    /// Adds the variable that `pattern` is the name of.
    fn add_binding(
        &mut self,
        pattern: &BindingPattern<'_>,
        annotation: Option<&TSTypeAnnotation<'_>>,
    ) {
        if let BindingPattern::BindingIdentifier(name) = pattern {
            self.add(name.span, annotation);
        }
    }
}

impl<'a> Visit<'a> for Declared {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.add_binding(&declarator.id, declarator.type_annotation.as_deref());
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_formal_parameter(&mut self, parameter: &FormalParameter<'a>) {
        self.add_binding(&parameter.pattern, parameter.type_annotation.as_deref());
        // It declares a property of the class too.
        if parameter.accessibility.is_some() || parameter.readonly {
            self.add(parameter.span, parameter.type_annotation.as_deref());
        }
        walk::walk_formal_parameter(self, parameter);
    }

    fn visit_ts_property_signature(&mut self, property: &TSPropertySignature<'a>) {
        self.add(property.span, property.type_annotation.as_deref());
        walk::walk_ts_property_signature(self, property);
    }

    fn visit_ts_method_signature(&mut self, method: &TSMethodSignature<'a>) {
        self.add_signature(method.span, &method.params, method.return_type.as_deref());
        walk::walk_ts_method_signature(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.add(property.span, property.type_annotation.as_deref());
        walk::walk_property_definition(self, property);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc::syntax::scope::ScopeFlags) {
        self.add(function.span, function.return_type.as_deref());
        walk::walk_function(self, function, flags);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        let gives = method.value.return_type.as_deref();
        if method.r#type == MethodDefinitionType::TSAbstractMethodDefinition
            && method.kind == MethodDefinitionKind::Method
        {
            self.add_signature(method.span, &method.value.params, gives);
        } else {
            self.add(method.span, gives);
        }
        walk::walk_method_definition(self, method);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.add(arrow.span, arrow.return_type.as_deref());
        walk::walk_arrow_function_expression(self, arrow);
    }
}

/// The literal unions in the type `id`.
///
/// The arguments of a type, the parts of a function and the values of a dictionary are
/// looked into. The properties of an object are not: each is a declaration of its own. Nor is a type inside
/// itself (`type Tree = [string, Tree[]]`): `around` has the ones it is in.
fn literal_texts(facts: &TsTypeFacts, id: TsTypeId, around: &mut Vec<TsTypeId>) -> LiteralTexts {
    let Some(ty) = facts.types.get(id).filter(|_| !around.contains(&id)) else {
        return LiteralTexts::default();
    };
    around.push(id);
    let mut inside = |parts: &[TsTypeId]| {
        let parts = parts.iter();
        LiteralTexts::around(parts.map(|part| literal_texts(facts, *part, around)))
    };
    let texts = match &ty.kind {
        TsTypeKind::Array { element, .. } => inside(&[*element]),
        TsTypeKind::Tuple { elements, .. } => inside(
            &elements
                .iter()
                .map(|element| element.ty)
                .collect::<Vec<_>>(),
        ),
        TsTypeKind::Named { type_arguments, .. } if !type_arguments.is_empty() => {
            inside(type_arguments)
        }
        TsTypeKind::Object(object) if let [signature] = object.call_signatures.as_slice() => {
            let parameters = signature.parameters.iter().map(|parameter| parameter.ty);
            inside(
                &parameters
                    .chain([signature.return_type])
                    .collect::<Vec<_>>(),
            )
        }
        // A dictionary: its keys are strings.
        TsTypeKind::Object(object) if let [index] = object.index_signatures.as_slice() => {
            let value = literal_texts(facts, index.value, around);
            LiteralTexts::around([LiteralTexts::default(), value])
        }
        TsTypeKind::Union { members, .. } => {
            let present: Vec<_> = members
                .iter()
                .filter(|member| !is_absent(facts, **member))
                .collect();
            if let [only] = present.as_slice() {
                literal_texts(facts, **only, around)
            } else {
                let texts = present.iter().map(|member| text_of(facts, **member));
                let name = ty.alias.as_ref().map(|alias| alias.symbol.name.clone());
                LiteralTexts {
                    own: texts
                        .collect::<Option<_>>()
                        .and_then(|texts| TextUnion::new(name, texts)),
                    inside: Vec::new(),
                }
            }
        }
        _ => LiteralTexts {
            own: text_of(facts, id).and_then(|text| TextUnion::new(None, vec![text])),
            inside: Vec::new(),
        },
    };
    around.pop();
    texts
}

/// Whether the type `id` has only absent values.
fn is_absent(facts: &TsTypeFacts, id: TsTypeId) -> bool {
    facts.types.get(id).is_some_and(|ty| {
        matches!(
            ty.kind,
            TsTypeKind::Undefined | TsTypeKind::Null | TsTypeKind::Void
        )
    })
}

/// The one text of the type `id`, if it is a string literal. A half of a
/// surrogate pair, which UTF-8 does not have, is none.
fn text_of(facts: &TsTypeFacts, id: TsTypeId) -> Option<String> {
    match &facts.types.get(id)?.kind {
        TsTypeKind::StringLiteral(text) if !text.contains(char::REPLACEMENT_CHARACTER) => {
            Some(text.clone())
        }
        TsTypeKind::EnumMember { value, .. } => text_of(facts, *value),
        _ => None,
    }
}
