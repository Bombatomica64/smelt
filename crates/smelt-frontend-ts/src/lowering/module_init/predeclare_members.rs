//! Class and interface member predeclaration: method fields of module classes
//! and call signatures of callable interfaces, declared before bodies read them.

use std::collections::HashSet;

use super::super::ModuleBuilder;
use crate::context::DeclaredInterface;
use crate::lowering::ty::element_params::RecordMembers;
use oxc::ast::ast::{
    BindingPattern, Class, ClassElement, Declaration, Expression, FormalParameter,
    IdentifierReference, MethodDefinitionKind, Program, PropertyKey, Statement, TSSignature,
};
use oxc::ast_visit::Visit;
use oxc::span::{GetSpan, Span};
use smelt_hir::{Field, Symbol, Type, Visibility};

impl ModuleBuilder<'_> {
    /// Predeclare instance-method member types for classes in a manifest-wide type pass.
    ///
    /// The metadata is stored with structural type fields so cyclic importers
    /// can type method calls before the class's runtime item is lowered.
    pub(in crate::lowering) fn predeclare_class_method_fields(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            self.record_declared_interface(statement);
            let class = match statement {
                Statement::ClassDeclaration(class) => Some(class),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::ClassDeclaration(class) => Some(class),
                    _ => None,
                },
                _ => None,
            };
            let Some(class) = class else { continue };
            let Some(name) = self.class_symbol_ahead(class) else {
                continue;
            };
            self.record_declared_members(name, class);
            if let Some(fields) = self.predeclared_class_fields(name, class)
                && !fields.is_empty()
            {
                self.ctx.type_alias_fields.write().insert(name, fields);
            }
        }
    }

    /// The symbol the declaration of `class` will use, so a crate-ambiguous class
    /// name attaches its predeclared members to ITS class rather than to the
    /// other module's class of the same spelling (see
    /// `module_qualified_type_name`).
    fn class_symbol_ahead(&mut self, class: &Class<'_>) -> Option<Symbol> {
        let name = class.id.as_ref()?.name.as_str();
        Some(
            self.classes
                .scoped_type_name(name)
                .or_else(|| self.module_qualified_type_name(name))
                .unwrap_or_else(|| self.intern_type_name(name)),
        )
    }

    /// The members of `class` its annotations type: its methods, and the fields
    /// of [`Self::predeclared_class_member_fields`]. Records its base and what
    /// its methods prove of their receiver as well.
    fn predeclared_class_fields(&mut self, name: Symbol, class: &Class<'_>) -> Option<Vec<Field>> {
        let type_params = self
            .push_type_parameter_scope(class.type_parameters.as_deref())
            .ok()?;
        let enclosing_this = self.enter_this_type(name, &type_params);
        let signatures = self.class_method_signatures(&class.body.body);
        let members = self.predeclared_class_member_fields(&class.body.body);
        self.record_receiver_predicates(&class.body.body);
        self.predeclare_class_base(name, class);
        self.this_type = enclosing_this;
        self.pop_type_parameter_scope();
        let mut fields = signatures
            .ok()?
            .into_iter()
            .map(|method| {
                let ty = self.signature_function_type(&method);
                Field {
                    name: method.name,
                    ty,
                    visibility: Visibility::Public,
                    optional: false,
                    span: method.span,
                }
            })
            .collect::<Vec<_>>();
        add_missing(&mut fields, members);
        Some(fields)
    }

    /// Record, for every class of this module, the base it extends and the types
    /// of the fields only an initializer gives (`n = 1`).
    ///
    /// The annotated members are predeclared for the whole crate
    /// ([`Self::predeclare_class_method_fields`]). An initializer may call a
    /// function, so it is typed here, once this module's signatures are known.
    pub(in crate::lowering) fn declare_module_class_fields(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            let Some(class) = declared_class(statement) else {
                continue;
            };
            let Some(name) = self.class_symbol_ahead(class) else {
                continue;
            };
            self.declare_class_ahead(name, class, Vec::new());
            if let Some(fields) = self.types.alias_fields(name).cloned() {
                self.ctx.type_alias_fields.write().insert(name, fields);
            }
        }
    }

    /// Record, for the whole crate, the members of this module's classes that no
    /// annotation types (`n = 1`, `get half() { .. }`), at the types the checker
    /// gives them.
    ///
    /// A module can read such a member of a class whose module lowers after its
    /// own: it imports the class for its type only, or the two are in a cycle.
    /// What names a type is declared for every module by now, but no function
    /// is, so nothing but the checker can say what an initializer or a getter
    /// gives. A callable member is left out, as
    /// [`Self::predeclared_class_member_fields`] says.
    pub(in crate::lowering) fn predeclare_inferred_members(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            let Some(class) = declared_class(statement).filter(|class| has_inferred_members(class))
            else {
                continue;
            };
            let Some(name) = self.class_symbol_ahead(class) else {
                continue;
            };
            let Ok(type_params) = self.push_type_parameter_scope(class.type_parameters.as_deref())
            else {
                continue;
            };
            let enclosing_this = self.enter_this_type(name, &type_params);
            let erasures = self.ctx.krate.erasures.len();
            let inferred = self.inferred_members(&class.body.body);
            // The class's own lowering logs the erasure of its types.
            self.ctx.krate.erasures.truncate(erasures);
            self.this_type = enclosing_this;
            self.pop_type_parameter_scope();
            if !inferred.is_empty() {
                let known = self.ctx.type_alias_fields.write();
                add_missing(known.entry(name).or_default(), inferred);
            }
        }
    }

    /// The instance members among `elements` with no annotation that the checker
    /// types, but for the callable ones.
    fn inferred_members(&mut self, elements: &[ClassElement<'_>]) -> Vec<Field> {
        let mut fields = Vec::new();
        for element in elements.iter().filter(|element| is_inferred(element)) {
            let Some(key) = element.property_key() else {
                continue;
            };
            if !self.is_resolvable_property_key(key) {
                continue;
            }
            let ty = match element {
                ClassElement::MethodDefinition(getter) => self.checker_method_return_type(getter),
                _ => self.checker_binding_type(key.span().start, key.span().end),
            };
            if let (Some(ty), Ok(name)) = (ty, self.property_key_symbol(key))
                && !self.type_mentions_unknown(ty)
                && !matches!(self.ctx.krate.types.get(ty), Some(Type::Function(_)))
            {
                fields.push(Field {
                    name,
                    ty,
                    visibility: Visibility::Public,
                    optional: false,
                    span: self.span(key.span().start, key.span().end),
                });
            }
        }
        fields
    }

    /// Declare each class, interface and type alias that `statements` of a body
    /// declare below a statement that names it, or that such a declaration names.
    ///
    /// JavaScript binds a class and TypeScript a type for its whole block, so a
    /// method or closure above the declaration may take an instance and read its
    /// fields, and an interface may extend one declared further down. A type is
    /// lowered here and again at its own statement, which replaces the item; of a
    /// class the members and the base are recorded.
    pub(in crate::lowering) fn declare_body_types_ahead<'s, 'src: 's>(
        &mut self,
        statements: impl IntoIterator<Item = &'s Statement<'src>>,
    ) {
        let ahead = named_ahead(statements);
        // A declaration may name another of them, so every name is bound first.
        for declared in &ahead {
            match declared.statement {
                Statement::ClassDeclaration(class) => self.shadow_outer_class(class),
                other => self.shadow_outer_type(declared.name, other.span().start),
            }
        }
        // The lowering of each at its own statement logs the erasure of its types,
        // and reports what cannot be lowered.
        let erasures = self.ctx.krate.erasures.len();
        let mut classes = Vec::new();
        for declared in dependencies_first(ahead) {
            match declared.statement {
                Statement::ClassDeclaration(class) => classes.push(&**class),
                Statement::TSInterfaceDeclaration(interface) => {
                    drop(self.interface_declaration(interface));
                }
                Statement::TSTypeAliasDeclaration(alias) => {
                    drop(self.type_alias_declaration(alias));
                }
                _ => {}
            }
        }
        self.ctx.krate.erasures.truncate(erasures);
        for class in classes {
            let Some(name) = self.class_symbol_ahead(class) else {
                continue;
            };
            let erasures = self.ctx.krate.erasures.len();
            let annotated = self
                .predeclared_class_fields(name, class)
                .unwrap_or_default();
            // The class's own lowering logs the erasure of its types.
            self.ctx.krate.erasures.truncate(erasures);
            self.declare_class_ahead(name, class, annotated);
        }
    }

    /// Record the members `annotated` of `class`, the fields its initializers
    /// type, and its base, under `name`.
    fn declare_class_ahead(&mut self, name: Symbol, class: &Class<'_>, annotated: Vec<Field>) {
        self.record_declared_members(name, class);
        let Ok(type_params) = self.push_type_parameter_scope(class.type_parameters.as_deref())
        else {
            return;
        };
        let enclosing_this = self.enter_this_type(name, &type_params);
        let erasures = self.ctx.krate.erasures.len();
        if let Some(heritage) = &class.heritage
            && let Expression::Identifier(identifier) = heritage.expression.without_parentheses()
            && let Ok((base, base_args)) =
                self.base_class_reference(identifier.name.as_str(), heritage)
            && base != name
        {
            self.types.set_class_base_ahead(name, base, base_args);
        }
        let initialized = self.initialized_class_fields(&class.body.body);
        self.ctx.krate.erasures.truncate(erasures);
        self.this_type = enclosing_this;
        self.pop_type_parameter_scope();
        let mut fields = self.types.alias_fields(name).cloned().unwrap_or_default();
        let known = fields.len();
        add_missing(&mut fields, annotated);
        add_missing(&mut fields, initialized);
        if fields.len() > known {
            self.types.set_alias_fields(name, fields);
        }
    }

    /// Record what the interface `statement` declares, if it does, asks of a value.
    /// Declarations of one name merge.
    fn record_declared_interface(&mut self, statement: &Statement<'_>) {
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        let Some(Declaration::TSInterfaceDeclaration(interface)) = declaration else {
            return;
        };
        let mut declared = DeclaredInterface::default();
        for member in &interface.body.body {
            let (key, optional) = match member {
                TSSignature::TSPropertySignature(property) => (&property.key, property.optional),
                TSSignature::TSMethodSignature(method) => (&method.key, method.optional),
                _ => {
                    declared.asks_more = true;
                    continue;
                }
            };
            if optional {
                continue;
            }
            if self.is_resolvable_property_key(key)
                && let Ok(required) = self.property_key_symbol(key)
            {
                declared.required.insert(required);
            } else {
                declared.asks_more = true;
            }
        }
        for heritage in &interface.extends {
            match heritage.type_name.get_identifier_reference() {
                Some(parent) => {
                    let parent = self.resolve_type_reference_symbol(parent.name.as_str());
                    declared.parents.insert(parent);
                }
                None => declared.asks_more = true,
            }
        }
        let spelling = interface.id.name.as_str();
        let name = self
            .module_qualified_type_name(spelling)
            .unwrap_or_else(|| self.intern_type_name(spelling));
        let known = self.ctx.declared_interfaces.entry(name).or_default();
        known.required.extend(declared.required);
        known.parents.extend(declared.parents);
        known.asks_more |= declared.asks_more;
    }

    /// Record that `name` is a class, and the instance members it spells.
    fn record_declared_members(&mut self, name: Symbol, class: &Class<'_>) {
        if class.declare {
            return;
        }
        let mut members = HashSet::new();
        for element in &class.body.body {
            let key = match element {
                ClassElement::MethodDefinition(method)
                    if !method.r#static && method.kind != MethodDefinitionKind::Constructor =>
                {
                    &method.key
                }
                ClassElement::PropertyDefinition(property) if !property.r#static => &property.key,
                _ => continue,
            };
            if !matches!(key, PropertyKey::PrivateIdentifier(_))
                && self.is_resolvable_property_key(key)
                && let Ok(member) = self.property_key_symbol(key)
            {
                members.insert(member);
            }
        }
        for param in parameter_properties(&class.body.body) {
            if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                members.insert(self.intern_source_name(binding.name.as_str()));
            }
        }
        self.ctx.declared_class_members.insert(name, members);
    }

    /// The own fields among `elements` that have an initializer and no
    /// annotation, at the type the initializer gives them.
    ///
    /// The class's own lowering reads the type here ([`Self::field_type_ahead`]),
    /// so a field has one type whichever comes first. Left out, and typed there,
    /// is a field whose type is not known in full yet, and a callable one, which
    /// is no method (see [`Self::predeclared_class_member_fields`]).
    fn initialized_class_fields(&mut self, elements: &[ClassElement<'_>]) -> Vec<Field> {
        let mut fields = Vec::new();
        for element in elements {
            let ClassElement::PropertyDefinition(property) = element else {
                continue;
            };
            if property.r#static
                || property.type_annotation.is_some()
                || matches!(property.key, PropertyKey::PrivateIdentifier(_))
                || !self.is_resolvable_property_key(&property.key)
            {
                continue;
            }
            let (Some(value), Ok(name)) =
                (&property.value, self.property_key_symbol(&property.key))
            else {
                continue;
            };
            fields.extend(self.initialized_field(name, value, property.key.span()));
        }
        for param in parameter_properties(elements) {
            if let (BindingPattern::BindingIdentifier(binding), None, Some(value)) =
                (&param.pattern, &param.type_annotation, &param.initializer)
            {
                let name = self.intern_source_name(binding.name.as_str());
                fields.extend(self.initialized_field(name, value, binding.span));
            }
        }
        fields
    }

    /// The field `name`, declared at `declared`, at the type of its initializer
    /// `value`, unless [`Self::initialized_class_fields`] leaves it out.
    fn initialized_field(
        &mut self,
        name: Symbol,
        value: &Expression<'_>,
        declared: Span,
    ) -> Option<Field> {
        let ty = self.declared_initializer_type(value, declared).ok()?;
        let known = !self.type_mentions_unknown(ty)
            && !matches!(self.ctx.krate.types.get(ty), Some(Type::Function(_)));
        known.then(|| Field {
            name,
            ty,
            visibility: Visibility::Public,
            optional: false,
            span: self.span(declared.start, declared.end),
        })
    }

    /// The type a statement above the class `class` already reads its field
    /// `name` at.
    pub(in crate::lowering) fn field_type_ahead(
        &self,
        class: Symbol,
        name: Symbol,
    ) -> Option<smelt_hir::TypeId> {
        self.types
            .alias_fields(class)?
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.ty)
    }

    /// Predeclare the call signatures of this module's callable interfaces
    /// (`interface TextRespond { (text: string): Response }`) crate-wide.
    ///
    /// A value of a callable-interface type is called through the interface's
    /// call signatures (`function_member_type`), which are otherwise recorded
    /// only when the interface's module lowers. An import cycle can lower a
    /// caller first — `c.text('..')` in a module ordered before the one that
    /// declares `get text(): TextRespond` — and the call then had no callable
    /// shape and was lowered as a method the class does not have.
    ///
    /// Only interfaces with no `extends` clause are recorded here, because
    /// inherited call signatures need the parents lowered; the interface's own
    /// lowering replaces the entry with the complete set either way.
    pub(in crate::lowering) fn predeclare_interface_call_signatures(
        &mut self,
        program: &Program<'_>,
    ) {
        for statement in &program.body {
            let interface = match statement {
                Statement::TSInterfaceDeclaration(interface) => interface,
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::TSInterfaceDeclaration(interface) => interface,
                    _ => continue,
                },
                _ => continue,
            };
            if !interface.extends.is_empty() {
                continue;
            }
            let signatures = interface
                .body
                .body
                .iter()
                .filter_map(|member| match member {
                    TSSignature::TSCallSignatureDeclaration(signature) => Some(signature),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if signatures.is_empty() {
                continue;
            }
            let name_text = interface.id.name.as_str();
            let name = self
                .module_qualified_type_name(name_text)
                .unwrap_or_else(|| self.intern_type_name(name_text));
            if self.ctx.interface_call_signatures.contains_key(&name)
                || self
                    .push_record_type_parameter_scope(
                        interface.type_parameters.as_deref(),
                        RecordMembers::Interface(interface),
                    )
                    .is_err()
            {
                continue;
            }
            let lowered = signatures
                .into_iter()
                .map(|signature| self.call_signature_to_hir(signature))
                .collect::<Result<Vec<_>, _>>();
            self.pop_type_parameter_scope();
            if let Ok(lowered) = lowered {
                self.ctx
                    .interface_call_signatures
                    .write()
                    .insert(name, lowered);
            }
        }
    }

    /// Whether `ty` names a callable interface that this module knows ONLY by
    /// the call signatures [`Self::predeclare_interface_call_signatures`]
    /// recorded — the interface itself is not lowered yet.
    ///
    /// Such a predeclared signature can be less precise than the interface's
    /// own lowering will be (a parameter type computed from a const object in
    /// another module is not known before that module lowers), so a call
    /// through a value of this type must not fix the callee's Rust type from
    /// it. The caller then calls the RECORD, whose `__smelt_call` slot the
    /// emitter invokes with the slot's final signature.
    pub(in crate::lowering) fn callable_interface_known_only_by_predeclaration(
        &self,
        ty: smelt_hir::TypeId,
    ) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.interfaces.call_signatures(*name).is_some() && self.find_interface(*name).is_none()
    }

    /// The non-method half of a class's predeclared member surface: every
    /// instance getter, own data property and constructor parameter property
    /// whose type the source annotates.
    ///
    /// An import cycle can lower a module that reads `c.req` or `c[KEY]` before
    /// the module declaring `c`'s class; without these entries the read had no
    /// declared type and fell to the erased `Unknown` path even though the
    /// annotation fixes it. Each member is recorded as a plain field of its
    /// declared READ type — exactly what HIR records for an accessor read once
    /// the class is lowered (the emitter picks the getter call from the class's
    /// descriptors).
    ///
    /// Left out, so the surface never claims more than it knows:
    /// * static members and `#private` names (not readable from another module);
    /// * members with no annotation (their type comes from the body, or from the
    ///   initializer, which [`Self::declare_module_class_fields`] types);
    /// * keys that are not static, including a computed key no const resolves;
    /// * callable members (a function type, or a callable interface such as
    ///   `get text(): TextRespond`): a predeclared callable entry is how a
    ///   cycle-early consumer recognizes a METHOD (`callbacks::closures`, the
    ///   member-call path), and a callable property or getter is not one — its
    ///   call must read the member first, which only the lowered class knows
    ///   how to do.
    fn predeclared_class_member_fields(&mut self, elements: &[ClassElement<'_>]) -> Vec<Field> {
        let mut fields = self.predeclared_parameter_properties(elements);
        for element in elements {
            let (key, annotation, optional, span) = match element {
                ClassElement::MethodDefinition(method)
                    if method.kind == MethodDefinitionKind::Get && !method.r#static =>
                {
                    let Some(annotation) = method.value.return_type.as_ref() else {
                        continue;
                    };
                    (&method.key, annotation, false, method.span)
                }
                ClassElement::PropertyDefinition(property) if !property.r#static => {
                    let Some(annotation) = property.type_annotation.as_ref() else {
                        continue;
                    };
                    (&property.key, annotation, property.optional, property.span)
                }
                _ => continue,
            };
            if matches!(key, PropertyKey::PrivateIdentifier(_))
                || !self.is_resolvable_property_key(key)
            {
                continue;
            }
            let Ok(name) = self.property_key_symbol(key) else {
                continue;
            };
            let Ok(ty) = self.property_type_in_class(name, |class| {
                class.ts_type_to_hir(&annotation.type_annotation)
            }) else {
                continue;
            };
            if matches!(self.ctx.krate.types.get(ty), Some(Type::Function(_))) {
                continue;
            }
            if fields.iter().any(|field: &Field| field.name == name) {
                continue;
            }
            fields.push(Field {
                name,
                ty,
                visibility: Visibility::Public,
                optional,
                span: self.span(span.start, span.end),
            });
        }
        fields
    }

    /// The annotated parameter properties of the constructor among `elements`
    /// (`constructor(public n: number)`), as
    /// [`Self::predeclared_class_member_fields`] records them.
    fn predeclared_parameter_properties(&mut self, elements: &[ClassElement<'_>]) -> Vec<Field> {
        let mut fields = Vec::new();
        for param in parameter_properties(elements) {
            let (BindingPattern::BindingIdentifier(binding), Some(annotation)) =
                (&param.pattern, &param.type_annotation)
            else {
                continue;
            };
            let Ok(annotated) = self.ts_type_to_hir(&annotation.type_annotation) else {
                continue;
            };
            if matches!(self.ctx.krate.types.get(annotated), Some(Type::Function(_))) {
                continue;
            }
            fields.push(Field {
                name: self.intern_source_name(binding.name.as_str()),
                ty: self.field_type_with_optional(annotated, param.optional),
                visibility: Visibility::Public,
                optional: false,
                span: self.span(param.span.start, param.span.end),
            });
        }
        fields
    }
}

/// The parameters among the constructor's in `elements` that declare a field.
fn parameter_properties<'a, 'b>(
    elements: &'b [ClassElement<'a>],
) -> impl Iterator<Item = &'b FormalParameter<'a>> {
    elements
        .iter()
        .filter_map(|element| match element {
            ClassElement::MethodDefinition(method)
                if method.kind == MethodDefinitionKind::Constructor =>
            {
                Some(&method.value.params.items)
            }
            _ => None,
        })
        .flatten()
        .filter(|param| param.accessibility.is_some() || param.readonly)
}

/// Append the fields of `more` that `fields` has no field of that name for.
fn add_missing(fields: &mut Vec<Field>, more: Vec<Field>) {
    for field in more {
        if fields.iter().all(|known| known.name != field.name) {
            fields.push(field);
        }
    }
}

/// The class `statement` declares, exported or not.
fn declared_class<'a, 'b>(statement: &'b Statement<'a>) -> Option<&'b Class<'a>> {
    let declaration = match statement {
        Statement::ExportDeclaration(export) => &export.declaration,
        other => other.as_declaration()?,
    };
    match declaration {
        Declaration::ClassDeclaration(class) if !class.declare => Some(class),
        _ => None,
    }
}

/// Whether `class` has a member only the checker types before the class is
/// lowered.
fn has_inferred_members(class: &Class<'_>) -> bool {
    class.body.body.iter().any(is_inferred)
}

/// Whether `element` is an instance member read by another module that has no
/// annotation: a field with an initializer, or a getter.
fn is_inferred(element: &ClassElement<'_>) -> bool {
    match element {
        ClassElement::PropertyDefinition(property) => {
            !property.r#static
                && property.type_annotation.is_none()
                && property.value.is_some()
                && !matches!(property.key, PropertyKey::PrivateIdentifier(_))
        }
        ClassElement::MethodDefinition(method) => {
            method.kind == MethodDefinitionKind::Get
                && !method.r#static
                && method.value.return_type.is_none()
                && !matches!(method.key, PropertyKey::PrivateIdentifier(_))
        }
        _ => false,
    }
}

/// Whether a module declares a class with members only the checker types before
/// the class is lowered ([`ModuleBuilder::predeclare_inferred_members`]).
pub(in crate::lowering) fn declares_inferred_members(program: &Program<'_>) -> bool {
    program
        .body
        .iter()
        .filter_map(declared_class)
        .any(has_inferred_members)
}

/// A class, interface or type alias that a statement above it names.
struct DeclaredAhead<'s, 'src> {
    /// Its bound name.
    name: &'s str,
    /// Its declaration.
    statement: &'s Statement<'src>,
    /// The names its declaration reads.
    reads: NamesRead<'src>,
}

/// The classes, interfaces and type aliases among `statements` that a statement
/// above them names, and those that such a declaration names in turn.
fn named_ahead<'s, 'src: 's>(
    statements: impl IntoIterator<Item = &'s Statement<'src>>,
) -> Vec<DeclaredAhead<'s, 'src>> {
    let mut above = NamesRead::default();
    let mut ahead = Vec::new();
    let mut waiting = Vec::new();
    for statement in statements {
        let name = match statement {
            Statement::ClassDeclaration(class) => class.id.as_ref().map(|id| id.name.as_str()),
            Statement::TSInterfaceDeclaration(interface) => Some(interface.id.name.as_str()),
            Statement::TSTypeAliasDeclaration(alias) => Some(alias.id.name.as_str()),
            _ => None,
        };
        let mut reads = NamesRead::default();
        reads.visit_statement(statement);
        let named = name.is_some_and(|name| above.names.contains(name));
        above.names.extend(&reads.names);
        if let Some(name) = name {
            let declared = DeclaredAhead {
                name,
                statement,
                reads,
            };
            if named {
                ahead.push(declared);
            } else {
                waiting.push(declared);
            }
        }
    }
    let mut visited = 0;
    while let Some(needing) = ahead.get(visited) {
        let (needed, others) = waiting
            .into_iter()
            .partition::<Vec<_>, _>(|declared| needing.reads.names.contains(declared.name));
        ahead.extend(needed);
        waiting = others;
        visited += 1;
    }
    ahead
}

/// `pending` with each declaration after those it names; declarations that name
/// each other keep their order.
fn dependencies_first<'s, 'src>(
    mut pending: Vec<DeclaredAhead<'s, 'src>>,
) -> Vec<DeclaredAhead<'s, 'src>> {
    let mut ordered = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let ready = pending.iter().position(|declared| {
            !pending.iter().any(|other| {
                other.name != declared.name && declared.reads.names.contains(other.name)
            })
        });
        ordered.push(pending.remove(ready.unwrap_or(0)));
    }
    ordered
}

/// The names the visited statements read, as values and as types.
#[derive(Default)]
struct NamesRead<'a> {
    /// The names found.
    names: HashSet<&'a str>,
}

impl<'a> Visit<'a> for NamesRead<'a> {
    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.names.insert(reference.name.as_str());
    }
}
