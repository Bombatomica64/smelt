//! Notes which declarations of a module state a union of string literals
//! ([`smelt_hir::literal_texts`]).
//!
//! The checker evaluates each annotation, so an alias, an imported type, `keyof`
//! and a mapped type are noted as the union they are. A declaration without an
//! annotation states nothing: `const unit = "day"` is a string that starts as
//! one text. A list written `as const` states its items: one of
//! `const VERBS = ["get", "post"] as const` is `"get" | "post"`.
//!
//! `keyof T` of a type parameter has no texts where it is written. The body that a
//! generic function has for one type (`decls/overload_bodies.rs`) has them, the names of
//! the properties of that type, and a note of that body alone says so:
//!
//! ```ts
//! function column<T>(rows: T[], key: keyof T) { return rows.map((row) => row[key]); }
//! column(sales, "qty");  // in the body for `Sale`, `key` is "id" | "price" | "qty"
//! ```

use oxc::ast::ast::{
    ArrowFunctionExpression, BindingPattern, Expression, FormalParameter, FormalParameters,
    Function, MethodDefinition, MethodDefinitionKind, MethodDefinitionType, Program,
    PropertyDefinition, TSMethodSignature, TSPropertySignature, TSTypeAnnotation,
    VariableDeclaration, VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::{GetSpan, Span};
use smelt_hir::literal_texts::{LiteralTextNote, LiteralTexts, NotedBody, TextUnion};
use smelt_hir::{BodyId, Function as HirFunction, Type, TypeId, TypeInterner};
use smelt_ts_model::model::TsDeferredKind;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::ModuleBuilder;
use super::support::source_spelling;
use super::ty::bound_access::is_callback;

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
                .map_or_default(|ty| Stated::at(facts, &|_, _| None).texts(ty))
        };
        let values = declared
            .found
            .iter()
            .map(|(declaration, annotation)| (*declaration, stated(*annotation)));
        let methods = declared.methods.iter().map(|(declaration, annotations)| {
            let parts = annotations.iter().map(|part| part.map_or_default(stated));
            (*declaration, LiteralTexts::around(parts))
        });
        let constants = declared.constants.iter().map(|(declaration, value)| {
            let ty = facts.type_id_at(&self.path, value.start, value.end);
            let items = ty.map_or_default(|ty| Stated::at(facts, &|_, _| None).items(ty));
            (*declaration, items)
        });
        let noted: Vec<_> = values
            .chain(methods)
            .chain(constants)
            .filter(|(_, texts)| !texts.is_empty())
            .map(|(declaration, texts)| LiteralTextNote {
                span: self.span(declaration.start, declaration.end),
                body: NotedBody::Every,
                texts,
            })
            .collect();
        self.ctx.krate.literal_texts.extend(noted);
    }

    /// The string literals that the type `ty` of the checker is one of. None where it is
    /// any other type.
    pub(in crate::lowering) fn literal_texts_of(&self, ty: TsTypeId) -> Vec<String> {
        let texts = self
            .ts_facts
            .and_then(|facts| Stated::at(facts, &|_, _| None).texts(ty).own);
        texts.map_or_default(|own| own.texts().to_vec())
    }

    /// Notes the literal unions that the declarations of `function` state in `lowered`,
    /// its body for the types its type parameters are in scope as, and in the bodies made
    /// with it: those from `first` on.
    pub(in crate::lowering) fn note_instance_texts(
        &mut self,
        function: &Function<'_>,
        lowered: &HirFunction,
        first: usize,
    ) {
        let (Some(facts), Some(own)) = (self.ts_facts, lowered.body) else {
            return;
        };
        let keys = |object: &str, key: Option<&str>| {
            let ty = self.types.param_type(object)?;
            let read = key.and_then(|key| self.names_read_as(ty, (object, key)));
            read.or_else(|| self.property_names(ty))
        };
        let mut declared = Declared::default();
        declared.visit_function(function, oxc::syntax::scope::ScopeFlags::empty());
        let mut noted = Vec::new();
        for (declaration, annotation) in &declared.found {
            let Some(ty) = facts.type_node_id_at(&self.path, annotation.start, annotation.end)
            else {
                continue;
            };
            let mut stated = Stated::at(facts, &keys);
            stated.beside_callbacks = true;
            let mut texts = stated.texts(ty);
            // The note of every body has what depends on no type parameter.
            if !stated.asked || texts.is_empty() {
                continue;
            }
            let span = self.span(declaration.start, declaration.end);
            if stated.passed_a_callback {
                // Which values the slot holds says its type in this body.
                let locals = |body: &smelt_hir::Body| {
                    let mut locals = body.locals.iter();
                    locals.find(|local| local.span == span).map(|own| own.ty)
                };
                let slot = (self.ctx.krate.bodies.get(own.0 as usize)).and_then(locals);
                texts = slot.map_or_default(|ty| beside_arms(&self.ctx.krate.types, texts, ty));
                if texts.is_empty() {
                    continue;
                }
            }
            if lowered.span == span {
                noted.push(note_in(own, span, &texts));
                continue;
            }
            for body in self.ctx.krate.bodies.iter().skip(first) {
                // A closure's answer is noted by the closure, which is in no local.
                let is_answer = body.blocks.first().is_some_and(|root| {
                    span.start <= root.span.start && root.span.end <= span.end && body.id != own
                });
                if is_answer || body.locals.iter().any(|local| local.span == span) {
                    noted.push(note_in(body.id, span, &texts));
                }
            }
        }
        self.ctx.krate.literal_texts.extend(noted);
    }

    /// The names of the properties of a record of type `ty`, which `keyof` of it is.
    /// `None` for another type, and for a record that has others.
    fn property_names(&self, ty: TypeId) -> Option<Vec<String>> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let names: Vec<_> = if let Some(class) = self.class_by_symbol(name) {
            let fields = class.fields.iter();
            let fields = fields.filter(|field| field.visibility == smelt_hir::Visibility::Public);
            let accessors = class.descriptors.iter().filter(|own| !own.is_static);
            fields
                .map(|field| field.name)
                .chain(accessors.map(|own| own.name))
                .collect()
        } else {
            let interface = self.find_interface(name)?;
            if interface.index.is_some() {
                return None;
            }
            let fields = interface.fields.iter().map(|field| field.name);
            fields
                .chain(interface.methods.iter().map(|method| method.name))
                .collect()
        };
        names
            .into_iter()
            .map(|own| source_spelling(&self.ctx.krate, own).map(str::to_owned))
            .collect()
    }
}

/// `texts`, which leave the callbacks of a union out, by the positions that they have in
/// the type `ty`: beside a callback, the texts are those of the arm that is a text.
fn beside_arms(types: &TypeInterner, texts: LiteralTexts, ty: TypeId) -> LiteralTexts {
    let Some(slot) = types.get(ty) else {
        return LiteralTexts::default();
    };
    let parts: Vec<TypeId> = slot.children().collect();
    let is_text = |ty: &TypeId| matches!(types.get(*ty), Some(Type::String));
    if texts.own.is_some() {
        return match slot {
            Type::String => texts,
            Type::Optional(inner, _) => beside_arms(types, texts, *inner),
            Type::Union(_) => parts
                .iter()
                .position(is_text)
                .map_or_default(|at| LiteralTexts {
                    own: None,
                    inside: vec![(at, texts)],
                }),
            _ => LiteralTexts::default(),
        };
    }
    let inside = texts.inside.into_iter().filter_map(|(at, part)| {
        let part = beside_arms(types, part, *parts.get(at)?);
        (!part.is_empty()).then_some((at, part))
    });
    LiteralTexts {
        own: None,
        inside: inside.collect(),
    }
}

/// The note that the declaration at `span` states `texts` in `body`.
fn note_in(body: BodyId, span: smelt_hir::Span, texts: &LiteralTexts) -> LiteralTextNote {
    LiteralTextNote {
        span,
        body: NotedBody::One(body),
        texts: texts.clone(),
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
    /// The variables without an annotation that start as a list written `as const`, each
    /// with that list.
    constants: Vec<(Span, Span)>,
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

    /// Adds the list or object that the constant `declarator` starts as. One that the
    /// program shares is where it is written (`module_init/identity_slots.rs`), and has
    /// what its variable states.
    fn add_shared(&mut self, declarator: &VariableDeclarator<'_>) {
        let Some(init) = &declarator.init else { return };
        let written = init.get_inner_expression();
        if !matches!(
            written,
            Expression::ArrayExpression(_) | Expression::ObjectExpression(_)
        ) {
            return;
        }
        if let Some(annotation) = declarator.type_annotation.as_deref() {
            self.add(init.span(), Some(annotation));
            if written.span() != init.span() {
                self.add(written.span(), Some(annotation));
            }
        } else if let Expression::TSAsExpression(constant) = init
            && matches!(constant.expression, Expression::ArrayExpression(_))
            && ModuleBuilder::is_const_type_assertion(&constant.type_annotation)
        {
            let places = [declarator.id.span(), init.span()];
            self.constants
                .extend(places.map(|place| (place, written.span())));
        }
    }
}

impl<'a> Visit<'a> for Declared {
    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                self.add_shared(declarator);
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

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

/// The names of the properties of the first type parameter that the second can be.
type Keys<'keys> = dyn Fn(&str, Option<&str>) -> Option<Vec<String>> + 'keys;

/// Reads the literal unions in a type.
struct Stated<'facts> {
    /// The types of the checker.
    facts: &'facts TsTypeFacts,
    /// The names of the properties of the type a type parameter is, by its name and that
    /// of the type parameter that is one of them.
    keys: &'facts Keys<'facts>,
    /// The type parameter whose bound is being read.
    bounded: Option<&'facts str>,
    /// The types that the one being read is inside of.
    around: Vec<TsTypeId>,
    /// Whether `keys` answered: what was read is so for that type only.
    asked: bool,
    /// Whether the texts of a union that has callbacks too are wanted.
    beside_callbacks: bool,
    /// Whether a callback was left out of a union.
    passed_a_callback: bool,
}

impl<'facts> Stated<'facts> {
    /// Reads the types of `facts`, with the properties `keys` of the type parameters.
    fn at(facts: &'facts TsTypeFacts, keys: &'facts Keys<'facts>) -> Self {
        Self {
            facts,
            keys,
            bounded: None,
            around: Vec::new(),
            asked: false,
            beside_callbacks: false,
            passed_a_callback: false,
        }
    }

    /// The literal unions in the type `id`.
    ///
    /// The arguments of a type, the parts of a function and the values of a dictionary are
    /// looked into. The properties of an object are not: each is a declaration of its own. Nor is a type inside
    /// itself (`type Tree = [string, Tree[]]`): `around` has the ones it is in.
    fn texts(&mut self, id: TsTypeId) -> LiteralTexts {
        let facts = self.facts;
        let Some(ty) = facts.types.get(id).filter(|_| !self.around.contains(&id)) else {
            return LiteralTexts::default();
        };
        self.around.push(id);
        let texts = match &ty.kind {
            TsTypeKind::Array { element, .. } => self.inside([*element]),
            TsTypeKind::Tuple { elements, .. } => {
                self.inside(elements.iter().map(|element| element.ty))
            }
            TsTypeKind::Named { type_arguments, .. } if !type_arguments.is_empty() => {
                self.inside(type_arguments.iter().copied())
            }
            TsTypeKind::Object(object) if let [signature] = object.call_signatures.as_slice() => {
                let parameters = signature.parameters.iter().map(|parameter| parameter.ty);
                self.inside(parameters.chain([signature.return_type]))
            }
            // A dictionary: its keys are strings.
            TsTypeKind::Object(object) if let [index] = object.index_signatures.as_slice() => {
                let value = self.texts(index.value);
                LiteralTexts::around([LiteralTexts::default(), value])
            }
            TsTypeKind::Union { members, .. } => {
                let mut present: Vec<_> = members
                    .iter()
                    .filter(|member| !is_absent(facts, **member))
                    .collect();
                if self.beside_callbacks {
                    let all = present.len();
                    present.retain(|member| !is_callback(facts, **member));
                    self.passed_a_callback |= present.len() < all;
                }
                if let [only] = present.as_slice() {
                    self.texts(**only)
                } else {
                    let name = ty.alias.as_ref().map(|alias| alias.symbol.name.clone());
                    let texts = present.iter().map(|member| self.texts_of(**member));
                    LiteralTexts {
                        own: texts
                            .collect::<Option<Vec<_>>>()
                            .and_then(|texts| TextUnion::new(name, texts.concat())),
                        inside: Vec::new(),
                    }
                }
            }
            // `K extends keyof T` is one of its bound's.
            TsTypeKind::TypeParameter {
                name,
                constraint: Some(bound),
                ..
            } => {
                let outer = self.bounded.replace(name);
                let texts = self.texts(*bound);
                self.bounded = outer;
                texts
            }
            _ => LiteralTexts {
                own: self
                    .texts_of(id)
                    .and_then(|texts| TextUnion::new(None, texts)),
                inside: Vec::new(),
            },
        };
        self.around.pop();
        texts
    }

    /// The union of the texts of the items of the list type `id`, which the checker has as
    /// a tuple and HIR as a list.
    fn items(&mut self, id: TsTypeId) -> LiteralTexts {
        let Some(TsTypeKind::Tuple { elements, .. }) = self.facts.types.get(id).map(|ty| &ty.kind)
        else {
            return LiteralTexts::default();
        };
        let texts = elements.iter().map(|element| self.texts_of(element.ty));
        let own = texts
            .collect::<Option<Vec<_>>>()
            .and_then(|texts| TextUnion::new(None, texts.concat()));
        let item = LiteralTexts {
            own,
            inside: Vec::new(),
        };
        LiteralTexts::around([item])
    }

    /// The unions in the type that is made of `parts`.
    fn inside(&mut self, parts: impl IntoIterator<Item = TsTypeId>) -> LiteralTexts {
        LiteralTexts::around(parts.into_iter().map(|part| self.texts(part)))
    }

    /// The texts of the type `id`, if it is a string literal or the names of the
    /// properties of a type parameter.
    fn texts_of(&mut self, id: TsTypeId) -> Option<Vec<String>> {
        let object = match &self.facts.types.get(id)?.kind {
            TsTypeKind::Deferred(TsDeferredKind::Index(of)) => &self.facts.types.get(*of)?.kind,
            _ => return text_of(self.facts, id).map(|text| vec![text]),
        };
        let TsTypeKind::TypeParameter { name, .. } = object else {
            return None;
        };
        let names = (self.keys)(name, self.bounded)?;
        self.asked = true;
        Some(names)
    }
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
