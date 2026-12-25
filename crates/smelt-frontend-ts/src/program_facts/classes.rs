//! The class declarations of a program and their candidate fields: which
//! classes form a hierarchy, what each declares, and which of its fields have
//! the shape that may lower as a method (see `own_method_fields`).

use std::collections::HashSet;

use oxc::ast::ast::{
    Class, ClassElement, Declaration, ExportDefaultDeclarationKind, Expression,
    MethodDefinitionKind, MethodDefinitionType, Program, PropertyDefinition,
    PropertyDefinitionType, PropertyKey, Statement,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::GetSpan;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

/// A class's identity: the location of its declaration as the checker
/// reports it (`TsSymbolRef::declaration`), the same for the declaration
/// itself and every instance type.
pub(super) type ClassKey = (String, u32);

/// One class declaration of the program.
pub(super) struct ClassFacts {
    /// Its identity.
    pub(super) key: ClassKey,
    /// Its base class, as the checker names it.
    pub(super) base: Option<ClassKey>,
    /// Whether it extends a value the checker names no class for (a mixin's
    /// `class extends Base` over a type parameter): it may extend any class.
    pub(super) base_unknown: bool,
    /// Every instance member name it declares (fields, methods, accessors,
    /// parameter properties).
    pub(super) members: Vec<String>,
    /// The name of every static property it declares (fields and accessors).
    pub(super) statics: Vec<String>,
    /// The instance properties among them, with how each is declared.
    pub(super) member_forms: Vec<MemberFacts>,
    /// Candidate fields: name and the start of the declaration, in `path`.
    pub(super) candidates: Vec<(String, u32)>,
    /// The source path the class is declared in.
    pub(super) path: String,
}

/// One instance property a class declares.
pub(super) struct MemberFacts {
    /// Its name.
    pub(super) name: String,
    /// The start of its declaration.
    pub(super) start: u32,
    /// How it is declared.
    pub(super) form: MemberForm,
}

/// How a class declares an instance property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberForm {
    /// `x = 1`, or a parameter property.
    Field,
    /// `abstract x: number`.
    AbstractProperty,
    /// `get x()` or `set x(value)`.
    Accessor,
    /// `abstract get x()` or `abstract set x(value)`.
    AbstractAccessor,
}

/// The class key the checker gives the declaration named at `span` (a class
/// name, or the expression a heritage clause extends).
/// The class key of a symbol: where the checker says it is declared.
pub(super) fn symbol_key(symbol: &smelt_ts_model::model::TsSymbolRef) -> Option<ClassKey> {
    let declaration = symbol.declaration.as_ref()?;
    Some((declaration.file.clone(), declaration.start))
}

/// The class a type at `start..end` of `path` names (an instance type or the
/// class declaration itself), as a [`ClassKey`].
pub(super) fn class_key_at(
    facts: &TsTypeFacts,
    path: &str,
    start: u32,
    end: u32,
) -> Option<ClassKey> {
    let ty = facts.type_at(path, start, end)?;
    let symbol = match &ty.kind {
        TsTypeKind::Named { symbol, .. } => symbol,
        TsTypeKind::Object(object) => object.symbol.as_ref()?,
        _ => return None,
    };
    let declaration = symbol.declaration.as_ref()?;
    Some((declaration.file.clone(), declaration.start))
}

/// Records every class of `program`, at any depth: module-level class
/// declarations hold the candidates, every class (a nested declaration, a
/// class expression, a mixin's `class extends Base`) may extend one.
pub(super) fn collect_classes(
    program: &Program<'_>,
    path: &str,
    facts: &TsTypeFacts,
    classes: &mut Vec<ClassFacts>,
) {
    let mut top_level = HashSet::new();
    for statement in &program.body {
        let class = match statement {
            Statement::ClassDeclaration(class) => class,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::ClassDeclaration(class) => class,
                _ => continue,
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::ClassDeclaration(class) => class,
                _ => continue,
            },
            _ => continue,
        };
        top_level.insert(class.span.start);
    }
    let mut collector = ClassCollector {
        facts,
        path,
        top_level: &top_level,
        classes,
    };
    collector.visit_program(program);
}

/// Visits every class of a module (see [`collect_classes`]).
struct ClassCollector<'facts, 'out> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// The module's path in the facts.
    path: &'out str,
    /// Start offsets of the module-level class declarations.
    top_level: &'out HashSet<u32>,
    /// Where classes go.
    classes: &'out mut Vec<ClassFacts>,
}

impl<'a> Visit<'a> for ClassCollector<'_, '_> {
    /// Records the class, then its nested classes.
    fn visit_class(&mut self, class: &Class<'a>) {
        let top_level = self.top_level.contains(&class.span.start);
        self.classes
            .push(class_facts(class, self.path, self.facts, top_level));
        walk::walk_class(self, class);
    }
}

/// The facts of one class. A class the checker does not name is keyed by its
/// own position; only a module-level one keeps candidates.
fn class_facts(class: &Class<'_>, path: &str, facts: &TsTypeFacts, top_level: bool) -> ClassFacts {
    let named = class
        .id
        .as_ref()
        .and_then(|id| class_key_at(facts, path, id.span.start, id.span.end));
    let top_level = top_level && named.is_some();
    let key = named.unwrap_or_else(|| (format!("{path}#anonymous"), class.span.start));
    let base = class.heritage.as_ref().map(|heritage| {
        let span = heritage.expression.span();
        class_key_at(facts, path, span.start, span.end)
    });
    let mut members = Vec::new();
    let mut member_forms = Vec::new();
    let mut candidates = Vec::new();
    for element in &class.body.body {
        match element {
            ClassElement::PropertyDefinition(property) if !property.r#static => {
                let Some(name) = property_name(&property.key) else {
                    continue;
                };
                if top_level && qualifies(property, facts, path) {
                    candidates.push((name.clone(), property.span.start));
                }
                member_forms.push(MemberFacts {
                    name: name.clone(),
                    start: property.span.start,
                    form: match property.r#type {
                        PropertyDefinitionType::PropertyDefinition => MemberForm::Field,
                        PropertyDefinitionType::TSAbstractPropertyDefinition => {
                            MemberForm::AbstractProperty
                        }
                    },
                });
                members.push(name);
            }
            ClassElement::MethodDefinition(method) if !method.r#static => {
                if method.kind == MethodDefinitionKind::Constructor {
                    for param in &method.value.params.items {
                        if (param.accessibility.is_some() || param.readonly)
                            && let Some(name) = param.pattern.get_identifier_name()
                        {
                            member_forms.push(MemberFacts {
                                name: name.to_string(),
                                start: param.span.start,
                                form: MemberForm::Field,
                            });
                            members.push(name.to_string());
                        }
                    }
                } else if let Some(name) = property_name(&method.key) {
                    let is_abstract =
                        method.r#type == MethodDefinitionType::TSAbstractMethodDefinition;
                    if method.kind != MethodDefinitionKind::Method {
                        member_forms.push(MemberFacts {
                            name: name.clone(),
                            start: method.span.start,
                            form: if is_abstract {
                                MemberForm::AbstractAccessor
                            } else {
                                MemberForm::Accessor
                            },
                        });
                    }
                    members.push(name);
                }
            }
            ClassElement::AccessorProperty(accessor) if !accessor.r#static => {
                if let Some(name) = property_name(&accessor.key) {
                    members.push(name);
                }
            }
            _ => {}
        }
    }
    ClassFacts {
        key,
        base_unknown: matches!(base, Some(None)),
        base: base.flatten(),
        members,
        statics: class
            .body
            .body
            .iter()
            .filter_map(static_property_name)
            .collect(),
        member_forms,
        candidates,
        path: path.to_owned(),
    }
}

/// The name of the static property `element` declares.
fn static_property_name(element: &ClassElement<'_>) -> Option<String> {
    match element {
        ClassElement::PropertyDefinition(property) if property.r#static => {
            property_name(&property.key)
        }
        ClassElement::AccessorProperty(accessor) if accessor.r#static => {
            property_name(&accessor.key)
        }
        ClassElement::MethodDefinition(method)
            if method.r#static && method.kind != MethodDefinitionKind::Method =>
        {
            property_name(&method.key)
        }
        _ => None,
    }
}

/// The UTF-8 name of a non-computed key.
fn property_name(key: &PropertyKey<'_>) -> Option<String> {
    key.static_name()?
        .into_cow_str()
        .map(std::borrow::Cow::into_owned)
}

/// Whether a field's own spelling allows it to lower as a method.
///
/// Besides the shape, every parameter the arrow leaves unannotated (typed by
/// the field's annotation, `header: SetHeaders = (name, value) => ..`) must
/// be a plain binding whose checker type names no type parameter: the method
/// takes that type ([`crate::lowering`]'s `contextual_parameter_type`), and a
/// contextual GENERIC signature (`json: Respond = (object) => ..` with
/// `type Respond = <T>(object: T) => ..`) has type parameters the method
/// would not declare.
fn qualifies(property: &PropertyDefinition<'_>, facts: &TsTypeFacts, path: &str) -> bool {
    let plain = property.r#type == PropertyDefinitionType::PropertyDefinition
        && !property.computed
        && !property.declare
        && !property.optional
        && !property.definite
        && property.decorators.is_empty()
        && matches!(property.key, PropertyKey::StaticIdentifier(_));
    let Some(Expression::ArrowFunctionExpression(arrow)) = &property.value else {
        return false;
    };
    if !plain {
        return false;
    }
    let params_typed = arrow.params.items.iter().all(|param| {
        param.type_annotation.is_some()
            || param.initializer.is_some()
            || contextual_type_is_closed(&param.pattern, facts, path)
    }) && arrow.params.rest.as_ref().is_none_or(|rest| {
        rest.type_annotation.is_some()
            || contextual_type_is_closed(&rest.rest.argument, facts, path)
    });
    if !params_typed {
        return false;
    }
    let mut lexical = LexicalBindingUse::default();
    lexical.visit_arrow_function_expression(arrow);
    !lexical.found
}

/// Whether the checker types the unannotated parameter `pattern` without
/// naming a type parameter (see [`qualifies`]).
fn contextual_type_is_closed(
    pattern: &oxc::ast::ast::BindingPattern<'_>,
    facts: &TsTypeFacts,
    path: &str,
) -> bool {
    let oxc::ast::ast::BindingPattern::BindingIdentifier(binding) = pattern else {
        return false;
    };
    facts
        .type_id_at(path, binding.span.start, binding.span.end)
        .is_some_and(|id| !mentions_type_parameter(facts, id, &mut HashSet::new()))
}

/// Whether the checker type `id` names a type parameter other than `this`
/// anywhere (or is a type the facts do not spell out).
fn mentions_type_parameter(
    facts: &TsTypeFacts,
    id: TsTypeId,
    seen: &mut HashSet<TsTypeId>,
) -> bool {
    if !seen.insert(id) {
        return false;
    }
    let Some(ty) = facts.types.get(id) else {
        return true;
    };
    let signature = |signature: &smelt_ts_model::model::TsSignature,
                     visited: &mut HashSet<TsTypeId>| {
        !signature.type_parameters.is_empty()
            || signature
                .parameters
                .iter()
                .any(|parameter| mentions_type_parameter(facts, parameter.ty, visited))
            || mentions_type_parameter(facts, signature.return_type, visited)
    };
    match &ty.kind {
        TsTypeKind::TypeParameter { is_this, .. } => !is_this,
        TsTypeKind::Deferred(_) | TsTypeKind::Truncated => true,
        TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => members
            .iter()
            .any(|member| mentions_type_parameter(facts, *member, seen)),
        TsTypeKind::Array { element, .. } => mentions_type_parameter(facts, *element, seen),
        TsTypeKind::Tuple { elements, .. } => elements
            .iter()
            .any(|element| mentions_type_parameter(facts, element.ty, seen)),
        TsTypeKind::Named {
            type_arguments,
            call_signatures,
            ..
        } => {
            type_arguments
                .iter()
                .any(|argument| mentions_type_parameter(facts, *argument, seen))
                || call_signatures.iter().any(|call| signature(call, seen))
        }
        TsTypeKind::Object(object) => {
            object
                .properties
                .iter()
                .any(|property| mentions_type_parameter(facts, property.ty, seen))
                || object
                    .call_signatures
                    .iter()
                    .any(|call| signature(call, seen))
        }
        _ => false,
    }
}

/// Finds a read of `arguments` or `new.target` that an arrow would take from
/// its enclosing constructor (it stops at nested non-arrow functions, which
/// have their own).
#[derive(Default)]
struct LexicalBindingUse {
    /// Whether one was found.
    found: bool,
}

impl<'a> Visit<'a> for LexicalBindingUse {
    /// Records a read of `arguments`.
    fn visit_identifier_reference(&mut self, identifier: &oxc::ast::ast::IdentifierReference<'a>) {
        if identifier.name == "arguments" {
            self.found = true;
        }
    }

    /// Records `new.target`.
    fn visit_new_target(&mut self, _target: &oxc::ast::ast::NewTarget) {
        self.found = true;
    }

    /// A nested `function` has its own `arguments` and `new.target`.
    fn visit_function(
        &mut self,
        _function: &oxc::ast::ast::Function<'a>,
        _flags: oxc::syntax::scope::ScopeFlags,
    ) {
    }
}
