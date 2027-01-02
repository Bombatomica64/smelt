//! Type-level declarations: type aliases, interfaces, type namespaces and the
//! structural members they share.

use std::collections::HashMap;

use crate::SmeltError;
use crate::context::QualifiedExport;
use crate::global_declarations::Home;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::state::interface_registry::LoweredInterface;
use crate::lowering::support::source_spelling;
use crate::lowering::ty::element_params::RecordMembers;
use crate::lowering::type_param_owners::TypeParamOwner;
use crate::lowering::{InterfaceHeritageRef, ModuleBuilder, js_str_text};
use crate::module_graph::{ExportResolution, ExportTarget};
use oxc::ast::ast::{
    BindingPattern, Declaration, Statement, TSExternalModuleDeclaration,
    TSNamespaceDeclarationBody, TSSignature,
};
use smelt_hir::{
    ErasureReason, Field, FunctionType, Interface, Item, MethodSig, ParamSig, Type, Visibility,
};

impl ModuleBuilder<'_> {
    /// The symbol a module-scope type declaration interns for its own name.
    ///
    /// One entry point for every type-level kind — `interface`, `type` alias,
    /// `enum` — so a name that is ambiguous across the crate takes this
    /// module's rendering of it whatever kind declared it. Ambiguity is
    /// cross-kind because the generated Rust has one type namespace: Hono's
    /// `interface Context { varIndex: number }` and its `class Context<E, P, I>`
    /// collided exactly as two classes do. See
    /// [`Self::module_qualified_type_name`] for the scheme and
    /// `manifest_type_renames` in the transpiler for how it is computed.
    ///
    /// `local_name` is the declaration's own identifier and `qualified_name` is
    /// that identifier after qualification has
    /// applied the active namespace path, which is what the rename map is keyed
    /// by: two modules may each declare a `Shop.Order`.
    pub(in crate::lowering) fn declared_type_name_symbol(
        &mut self,
        local_name: &str,
        qualified_name: &str,
    ) -> smelt_hir::Symbol {
        // A block- or suite-local declaration bound to a scoped symbol by
        // `shadow_outer_type` is declared under that symbol; the binding ends
        // with its scope.
        if local_name == qualified_name
            && let Some(symbol) = self.classes.scoped_type_name(local_name)
        {
            return symbol;
        }
        if let Some(symbol) = self.module_qualified_type_name(qualified_name) {
            return symbol;
        }
        self.intern_type_name(qualified_name)
    }

    /// Let `name_text` name the type `item` for the whole module.
    ///
    /// One declared in a body or a block is named only there, by the symbol
    /// [`Self::resolve_type_reference_symbol`] answers: bound here it outlived its
    /// block, and hid a value of the module with the same name.
    fn name_type_item(&mut self, name_text: String, item: smelt_hir::ItemId) {
        if !self.classes.in_body() {
            self.items.insert(name_text, item);
        }
    }

    /// Lower a TypeScript type alias declaration to HIR.
    ///
    /// An alias whose right-hand side is a *callable object* — a call signature
    /// plus named members, written either as a type literal or as an
    /// intersection — declares exactly what the `interface` spelling of the same
    /// shape declares, so it lowers to an interface item under the alias's own
    /// name and type parameters (see `decls::callable_object`). Every other
    /// alias keeps the erasing type-alias lowering below.
    pub(in crate::lowering) fn type_alias_declaration(
        &mut self,
        alias: &oxc::ast::ast::TSTypeAliasDeclaration<'_>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let local_name_text = alias.id.name.as_str();
        let name_text = self.types.qualify(local_name_text);
        let name = self.declared_type_name_symbol(local_name_text, &name_text);
        let becomes_interface =
            matches!(
                alias.type_annotation,
                oxc::ast::ast::TSType::TSTypeLiteral(_)
            ) || Self::ts_type_is_callable_object_surface(&alias.type_annotation);
        let type_params = if becomes_interface {
            self.push_record_type_parameter_scope(
                alias.type_parameters.as_deref(),
                RecordMembers::Alias(&alias.type_annotation),
            )?
        } else {
            self.push_alias_type_parameter_scope(
                alias.type_parameters.as_deref(),
                &alias.type_annotation,
            )?
        };
        let surface = self
            .callable_object_surface_members(&alias.type_annotation)
            .ok()
            .flatten();
        if let Some(members) = surface {
            self.pop_type_parameter_scope();
            let span = self.span(alias.span.start, alias.span.end);
            let item = self.register_callable_object_interface(
                name,
                &name_text,
                type_params,
                members,
                span,
            );
            self.name_type_item(name_text, item);
            return Ok(item);
        }
        // An alias of a plain object type (`type R = { a: string; b?: number }`)
        // declares exactly the structural type `interface R { .. }` declares,
        // so it lowers to the same interface item and gets the same generated
        // struct. A literal with an index signature is a dictionary and keeps
        // the alias lowering, unless it names members too.
        // Every key must name a fixed member. A computed key that resolves to
        // no static name (a block-local `const k = Symbol()`, evaluated anew
        // on each run of its block) is a runtime key, so the shape is a keyed
        // record like the literal that builds it; as a struct it lost that
        // member entirely and no literal could be built as it.
        if let oxc::ast::ast::TSType::TSTypeLiteral(literal) = &alias.type_annotation
            && !literal.members.is_empty()
            && Self::is_record_literal(&literal.members)
            && literal.members.iter().all(|member| match member {
                TSSignature::TSPropertySignature(property) => {
                    !property.computed || self.is_resolvable_property_key(&property.key)
                }
                TSSignature::TSMethodSignature(method) => {
                    !method.computed || self.is_resolvable_property_key(&method.key)
                }
                _ => true,
            })
        {
            let mut members = StructuralMembers::default();
            let lowered = self.lower_structural_members(&literal.members, &mut members);
            self.pop_type_parameter_scope();
            lowered?;
            let span = self.span(alias.span.start, alias.span.end);
            let item = self.push_lowered_interface(
                name,
                name_text.clone(),
                type_params,
                Vec::new(),
                members,
                span,
            );
            self.name_type_item(name_text, item);
            return Ok(item);
        }
        let result = self.ts_type_to_hir(&alias.type_annotation);
        let decode_facts = self.alias_decode_facts_of(&alias.type_annotation);
        let fields = self.type_fields_from_ts(&alias.type_annotation).ok();
        let is_callable_object = Self::ts_type_is_callable_object_surface(&alias.type_annotation);
        // An alias of a class intersected with type-only brands names the
        // class (decision G): its brand fields are no record of its own.
        let names_brand_class = match alias.type_annotation.without_parenthesized() {
            oxc::ast::ast::TSType::TSIntersectionType(intersection) => self
                .type_only_brand_class(intersection)
                .map(|class| class.is_some()),
            _ => Ok(false),
        };
        self.pop_type_parameter_scope();
        let mut ty = result?;
        if type_params.is_empty() {
            ty = self.ctx.krate.types.close_recursion(name, ty);
        }
        let names_brand_class = names_brand_class?;
        if is_callable_object {
            self.types.mark_callable_object_alias(name);
            self.ctx.callable_object_aliases.write().insert(name);
        }
        // An alias of an intersection of records names what that is: a struct,
        // a union of structs, or `never`.
        let names_record_intersection =
            matches!(
                alias.type_annotation.without_parenthesized(),
                oxc::ast::ast::TSType::TSIntersectionType(_)
            ) && (matches!(self.ctx.krate.types.get(ty), Some(Type::Never))
                || self.is_record_or_union(ty));
        // An alias that NAMES a nominal type (`type IdContext = Context<Env,
        // '/:id'>`, `type A = SomeInterface`) is that type: a reference to the
        // alias must lower to the class or interface it names. Recording the
        // target's fields as the ALIAS's own made every reference resolve to a
        // nominal record called after the alias (see the alias arm of
        // `type_reference_to_hir`), which no struct backs, so it erased: Hono's
        // `IdContext`-typed handlers saw `c` as `SmeltUnknown` and read
        // `c.req.param(..)` dynamically. Only a structural right-hand side (an
        // object type, an intersection, a mapped type) is a record of its own.
        // Only a reference that SPELLS the class is that class: a utility
        // type over it (`Partial<Body & {..}>`, `Pick<..>`) also lowers to the
        // class symbol here, but its members differ (Hono's `BodyCache`), so
        // it keeps the alias's own fields.
        let names_nominal_type = match (self.ctx.krate.types.get(ty), &alias.type_annotation) {
            (
                Some(Type::Class { name: target, .. }),
                oxc::ast::ast::TSType::TSTypeReference(reference),
            ) if *target != name => {
                let spelled = match &reference.type_name {
                    oxc::ast::ast::TSTypeName::IdentifierReference(ident) => {
                        Some(ident.name.as_str())
                    }
                    _ => None,
                };
                let target_name = source_spelling(&self.ctx.krate, *target);
                spelled.is_some_and(|spelled| {
                    target_name.is_some_and(|target_name| {
                        target_name == spelled
                            || self
                                .imports
                                .imported_name(spelled)
                                .is_some_and(|imported| imported == target_name)
                    })
                })
            }
            _ => false,
        };
        let span = self.span(alias.span.start, alias.span.end);
        if let Some(fields) = fields
            && !fields.is_empty()
            && !names_nominal_type
            && !names_record_intersection
            && !names_brand_class
            && !self.is_record_of(ty, &fields, span)
        {
            self.types.set_alias_fields(name, fields.clone());
            self.ctx.type_alias_fields.write().insert(name, fields);
        } else if self
            .find_type_alias(name)
            .is_some_and(|earlier| earlier.span.file == self.file_id)
        {
            // A later declaration of the name in this file (block-local aliases
            // of one name in successive tests) replaces the earlier one, fields
            // included.
            self.types.clear_alias_fields(name);
            self.ctx.type_alias_fields.write().remove(&name);
        }
        let item = self
            .ctx
            .krate
            .push_item(Item::TypeAlias(smelt_hir::TypeAlias {
                name,
                type_params,
                ty,
                span,
                decode_facts,
            }));
        self.name_type_item(name_text, item);
        Ok(item)
    }

    /// Whether an object type with `members` is a struct: it names at least one
    /// member, and what it does not name is under a dictionary
    /// ([`Interface::index`]), which an array is not.
    pub(in crate::lowering) fn is_record_literal(members: &[TSSignature<'_>]) -> bool {
        let mut names_one = false;
        members.iter().all(|member| {
            let is_named = matches!(
                member,
                TSSignature::TSPropertySignature(_) | TSSignature::TSMethodSignature(_)
            );
            names_one |= is_named;
            is_named || matches!(member, TSSignature::TSIndexSignature(_))
        }) && names_one
            && !Self::admits_an_array(members)
    }

    /// Whether an array is a value of an object type with `members`: it has an index signature over
    /// `number`, and none over `string`, which an array has not.
    pub(in crate::lowering) fn admits_an_array(members: &[TSSignature<'_>]) -> bool {
        use oxc::ast::ast::TSType;
        let has_index = |is_key: fn(&TSType<'_>) -> bool| {
            members.iter().any(|member| {
                matches!(member, TSSignature::TSIndexSignature(index)
                    if is_key(&index.parameter.type_annotation.type_annotation))
            })
        };
        has_index(|key| matches!(key, TSType::TSNumberKeyword(_)))
            && !has_index(|key| matches!(key, TSType::TSStringKeyword(_)))
    }

    /// Lower a TypeScript interface declaration to HIR.
    pub(in crate::lowering) fn interface_declaration(
        &mut self,
        interface: &oxc::ast::ast::TSInterfaceDeclaration<'_>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let local_name_text = interface.id.name.as_str();
        let name_text = self.types.qualify(local_name_text);
        let name = self.declared_type_name_symbol(local_name_text, &name_text);
        if Self::admits_an_array(&interface.body.body) {
            self.classes.mark_array_like(name);
        }
        let type_params = self.push_record_type_parameter_scope(
            interface.type_parameters.as_deref(),
            RecordMembers::Interface(interface),
        )?;
        if let Some(ty) = self.interface_dictionary(name, interface) {
            self.pop_type_parameter_scope();
            let span = self.span(interface.span.start, interface.span.end);
            return Ok(self.push_dictionary_interface((name, name_text), type_params, ty?, span));
        }
        let mut declared = StructuralMembers::default();
        let mut heritage_refs = Vec::new();
        let result = self.interface_members(interface, &mut declared, &mut heritage_refs);
        self.pop_type_parameter_scope();
        result?;
        if let Some(additions) = self.ctx.interface_additions.get(&name) {
            for addition in additions.values() {
                declared.add(&addition.members);
                heritage_refs.extend(addition.extends.iter().cloned());
            }
        }
        Ok(self.push_lowered_interface(
            name,
            name_text,
            type_params,
            heritage_refs,
            declared,
            self.span(interface.span.start, interface.span.end),
        ))
    }

    /// Add what `interface` declares, and what it takes from the interfaces it
    /// extends, to `members`, and those interfaces to `heritage_refs`.
    fn interface_members(
        &mut self,
        interface: &oxc::ast::ast::TSInterfaceDeclaration<'_>,
        members: &mut StructuralMembers,
        heritage_refs: &mut Vec<InterfaceHeritageRef>,
    ) -> Result<(), SmeltError> {
        let mut slots = HashMap::new();
        for heritage in &interface.extends {
            let (parent_name, parent_args) = self.interface_heritage(heritage)?;
            let (parent_name, parent_args) =
                self.record_named_by_alias(parent_name, parent_args, heritage.span)?;
            if self.ctx.krate.symbols.get(parent_name) == Some("Date") {
                continue;
            }
            heritage_refs.push(InterfaceHeritageRef {
                parent: parent_name,
                args: parent_args.clone(),
            });
            if self.find_interface(parent_name).is_none() {
                if let Some(dictionary) = self.heritage_dictionary(heritage) {
                    members.index = Some(dictionary?);
                }
                // An extended name that is not a lowerable user interface
                // resolves instead to a type alias, a `typeof`/namespace or
                // value import, a dotted/qualified library type, or a global
                // ambient lib type such as `Array`/`ArrayLike`. None of these
                // can contribute structural fields here, but TypeScript has
                // already validated the heritage, so the child interface
                // keeps its own members and the parent is treated as an
                // opaque base rather than blocking the whole file.
                continue;
            }
            // Parents whose members contradict each other are an interface
            // still: its own declarations settle them.
            let span = self.span(heritage.span.start, heritage.span.end);
            self.inherit_members((&mut *members, &mut slots), parent_name, &parent_args, span)?;
        }

        self.lower_structural_members(&interface.body.body, members)
    }

    /// Lower what a `declare module "./conf" { interface Conf { .. } }` adds to
    /// the interfaces of another module, for that module's own lowering of them
    /// to take in ([`crate::HirCtx::interface_additions`]).
    ///
    /// Each member is lowered here, where the names it uses mean something. An
    /// interface the other module does not export adds to none.
    pub(in crate::lowering) fn interface_additions(
        &mut self,
        block: &TSExternalModuleDeclaration<'_>,
    ) -> Result<Vec<smelt_hir::ItemId>, SmeltError> {
        let mut items = Vec::new();
        let specifier = js_str_text(block.id.value);
        let statements = block.body.iter().flat_map(|body| &body.body);
        for statement in statements {
            let declaration = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                other => other.as_declaration(),
            };
            let Some(Declaration::TSInterfaceDeclaration(interface)) = declaration else {
                continue;
            };
            let Some(ExportResolution::Found(ExportTarget::Binding(declared))) =
                self.resolve_import(&specifier, interface.id.name.as_str())
            else {
                continue;
            };
            items.extend(self.add_to_interface(&declared, interface)?);
        }
        Ok(items)
    }

    /// Lower the global interfaces `statements` declare that are declared in
    /// another module, for that module's own lowering of them to take in; see
    /// [`crate::global_declarations`].
    pub(in crate::lowering) fn global_additions(
        &mut self,
        statements: &[Statement<'_>],
    ) -> Result<Vec<smelt_hir::ItemId>, SmeltError> {
        let mut items = Vec::new();
        for statement in statements {
            let declaration = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                other => other.as_declaration(),
            };
            match declaration {
                Some(Declaration::TSInterfaceDeclaration(interface)) => {
                    let path = self.types.qualify(interface.id.name.as_str());
                    let home = self.ctx.module_graph.global_home(&self.module_key, &path);
                    if let Some(Home::Declared(declared)) = home.cloned() {
                        items.extend(self.add_to_interface(&declared, interface)?);
                    }
                }
                Some(Declaration::TSNamespaceDeclaration(namespace)) => {
                    let TSNamespaceDeclarationBody::TSModuleBlock(block) = &namespace.body else {
                        continue;
                    };
                    self.types.push_namespace(namespace.id.name.to_string());
                    let added = self.global_additions(&block.body);
                    self.types.pop_namespace();
                    items.extend(added?);
                }
                _ => {}
            }
        }
        Ok(items)
    }

    /// Lower `interface`, another declaration of `declared`, for the lowering of
    /// that one to take in. Returns the item it makes when `declared` is a class.
    fn add_to_interface(
        &mut self,
        declared: &QualifiedExport,
        interface: &oxc::ast::ast::TSInterfaceDeclaration<'_>,
    ) -> Result<Option<smelt_hir::ItemId>, SmeltError> {
        let target = self.type_symbol_of(declared);
        // The declarations of one interface have the same type parameters.
        for param in interface
            .type_parameters
            .iter()
            .flat_map(|list| &list.params)
        {
            let owner = TypeParamOwner {
                module: Some(declared.module.clone()),
                item: declared.name.clone(),
                written: None,
            };
            self.type_param_owners.insert(param.span.start, owner);
        }
        let type_params = self.push_type_parameter_scope(interface.type_parameters.as_deref())?;
        let mut members = StructuralMembers::default();
        let mut extends = Vec::new();
        let result = self.interface_members(interface, &mut members, &mut extends);
        self.pop_type_parameter_scope();
        result?;
        self.ctx
            .interface_additions
            .entry(target)
            .or_default()
            .insert(
                (self.module_key.clone(), interface.span.start),
                InterfaceAddition { members, extends },
            );
        let adds_to_class = self
            .ctx
            .module_graph
            .module(&declared.module)
            .is_some_and(|record| record.names_class(&declared.name));
        Ok(adds_to_class
            .then(|| self.push_class_additions(target, &declared.name, type_params, interface)))
    }

    /// The interface `declare module` blocks merge into the class `class`, which
    /// no declaration of the class's own module is: what each adds, in one
    /// interface of its name. `interface` is the addition being lowered.
    fn push_class_additions(
        &mut self,
        class: smelt_hir::Symbol,
        class_name: &str,
        type_params: Vec<smelt_hir::TypeParamDef>,
        interface: &oxc::ast::ast::TSInterfaceDeclaration<'_>,
    ) -> smelt_hir::ItemId {
        let span = self.find_interface(class).map_or_else(
            || self.span(interface.span.start, interface.span.end),
            |known| known.span,
        );
        let mut declared = StructuralMembers::default();
        let mut extends = Vec::new();
        for addition in self
            .ctx
            .interface_additions
            .get(&class)
            .into_iter()
            .flat_map(std::collections::BTreeMap::values)
        {
            declared.add(&addition.members);
            extends.extend(addition.extends.iter().cloned());
        }
        self.push_lowered_interface(
            class,
            class_name.to_owned(),
            type_params,
            extends,
            declared,
            span,
        )
    }

    /// Push an interface item for lowered members and record its sidecars.
    ///
    /// Shared by `interface I { .. }` and by an object-shaped `type I = { .. }`,
    /// which declares the same structural type (see `type_alias_declaration`).
    /// Register an interface the frontend synthesizes (no source declaration),
    /// such as the record `Partial<X>` names; see
    /// `ModuleBuilder::partial_record_type`.
    pub(in crate::lowering) fn push_synthesized_interface(
        &mut self,
        name: smelt_hir::Symbol,
        name_text: String,
        type_params: Vec<smelt_hir::TypeParamDef>,
        members: StructuralMembers,
        span: smelt_hir::Span,
    ) -> smelt_hir::ItemId {
        let item = self.push_lowered_interface(
            name,
            name_text.clone(),
            type_params,
            Vec::new(),
            members,
            span,
        );
        self.name_type_item(name_text, item);
        item
    }

    /// Adds the interface `name`, or completes it when it was predeclared.
    fn push_lowered_interface(
        &mut self,
        name: smelt_hir::Symbol,
        name_text: String,
        type_params: Vec<smelt_hir::TypeParamDef>,
        heritage_refs: Vec<InterfaceHeritageRef>,
        members: StructuralMembers,
        span: smelt_hir::Span,
    ) -> smelt_hir::ItemId {
        let StructuralMembers {
            mut fields,
            methods,
            call_signatures,
            construct_signatures,
            index_value_ty,
            index,
            decode_facts,
            ..
        } = members;
        // Method signatures describe callable members. Generated Rust interface
        // structs only carry data fields, so each declared method is also given
        // a function-typed storage field of the same name. This lets a value
        // typed as the interface be invoked through the ordinary field-call
        // machinery (`receiver.method` is a function value; `receiver.method()`
        // is a closure call) exactly like a class virtual-method field, and lets
        // an object literal satisfy the interface by supplying the method as a
        // property. The `methods` list is retained so class `implements`
        // validation continues to match a class method against the requirement.
        self.add_interface_method_fields(&mut fields, &methods);
        // A callable interface (`interface F { (x: T): R; prop: … }`) is, at
        // runtime, a function value that also carries own properties. The
        // generated Rust interface struct stores the ordinary data/method
        // fields, but it also needs a slot for the underlying callable so a
        // value typed as this interface can be invoked. Append a synthetic
        // `__smelt_call` storage field whose type is the first call signature's
        // `Type::Function` (for a single signature or same-shape overloads), or
        // else what `overloaded_call_signature_slot_type` answers for the set,
        // so the struct def, `Default`, `into_smelt_unknown`, and struct-literal
        // construction all pick it up through the existing field machinery. The
        // erased callable is what `into_smelt_unknown` writes under the matching
        // `"__smelt_call"` object key that call routing later extracts.
        self.add_interface_call_signature_field(&mut fields, &call_signatures);
        let interface = Interface {
            name,
            span,
            type_params,
            extends: heritage_refs
                .iter()
                .map(|heritage| smelt_hir::InterfaceHeritage {
                    parent: heritage.parent,
                    args: heritage.args.clone(),
                })
                .collect(),
            fields,
            methods,
            index,
            decode_facts,
        };
        // The same declaration is lowered more than once: the predeclaration
        // passes run before every module is known, and the module's own
        // lowering runs again once they all are. Each later lowering sees more
        // of the crate (an alias another file declares), so it REPLACES the
        // earlier item instead of appending a second one. Appending left the
        // first, least-resolved copy as the one the backend emits (it keeps
        // the first item per name), while the frontend's own lookups already
        // took the latest: Hono's `ContextOptions.notFoundHandler` kept the
        // placeholder for `NotFoundHandler<E>` and erased to `SmeltUnknown`
        //. Separate declarations of
        // one name (interface merging, a `.d.ts` then its `.ts`) have
        // different spans and are still appended.
        // `upsert_interface` holds that rule for every interface-push site.
        let item = self.ctx.krate.upsert_interface(interface);
        // One call records the item, the locally-lowered mark and every sidecar
        // together; see `InterfaceRegistry` for why they cannot be split.
        self.interfaces.register_lowered(LoweredInterface {
            name,
            name_text,
            item,
            extends: heritage_refs.clone(),
            call_signatures: call_signatures.clone(),
            construct_signatures: construct_signatures.clone(),
            index_value_ty,
        });
        // Mirror the same facts into the shared context for later modules.
        self.ctx
            .interface_extends
            .write()
            .insert(name, heritage_refs);
        self.ctx
            .interface_call_signatures
            .write()
            .insert(name, call_signatures);
        if !construct_signatures.is_empty() {
            self.ctx
                .interface_construct_signatures
                .write()
                .insert(name, construct_signatures);
        }
        if let Some(index_value_ty) = index_value_ty {
            self.ctx
                .interface_index_values
                .write()
                .insert(name, index_value_ty);
        }
        item
    }

    /// Add function-typed storage fields for an interface's method signatures.
    ///
    /// A TypeScript interface method such as `count(): number` is a callable
    /// member, but the generated Rust interface struct only stores data fields.
    /// This mirrors the class virtual-method-field lowering
    /// (`add_virtual_class_method_fields`): each method becomes a field of the
    /// same name whose type is the corresponding `Type::Function`, so
    /// `receiver.count` reads a callable value and `receiver.count()` lowers
    /// through the shared field-call path instead of the class-only
    /// `resolve_method` machinery. An existing data field of the same name (for
    /// example a method also declared as a property signature) is left
    /// untouched.
    pub(in crate::lowering) fn add_interface_method_fields(
        &mut self,
        fields: &mut Vec<Field>,
        methods: &[MethodSig],
    ) {
        for method in methods {
            if fields.iter().any(|field| field.name == method.name) {
                continue;
            }
            let function_ty = self.finish_interface_call_type(method.function_type());
            fields.push(Field {
                name: method.name,
                ty: function_ty,
                visibility: method.visibility,
                optional: false,
                span: method.span,
            });
        }
    }

    /// Add the synthetic `__smelt_call` storage field for a callable interface.
    ///
    /// A TypeScript interface with one or more call signatures
    /// (`interface F { (x: T): R; … }`) describes a value that is invoked like a
    /// function while still carrying its declared data/method fields. The
    /// generated Rust interface struct cannot itself be a closure, so the
    /// underlying callable is kept in a dedicated `__smelt_call` field. Its type
    /// is `Type::Function` of the first signature when there is one signature
    /// or every overload has the same shape (`overloaded_call_signature_slot_type`
    /// answers `None`), and that helper's merged or erased slot type otherwise.
    /// Call routing invokes a value of this
    /// interface by erasing it (`into_smelt_unknown`, which writes this field
    /// under the `"__smelt_call"` object key) and extracting that callable.
    ///
    /// The name matches the object key produced by `CallableObjectAssign`
    /// construction (`callable_object_assign_text`) and read by the erased-call
    /// coercion. An existing field named `__smelt_call` (which user source can
    /// legally declare) is left untouched. Interfaces with no call signature are
    /// unchanged.
    pub(in crate::lowering) fn add_interface_call_signature_field(
        &mut self,
        fields: &mut Vec<Field>,
        call_signatures: &[FunctionType],
    ) {
        let Some(signature) = call_signatures.first() else {
            return;
        };
        let name = self
            .ctx
            .krate
            .symbols
            .intern_synthesized(&smelt_hir::SynthesizedName::new("__smelt_call"));
        if fields.iter().any(|field| field.name == name) {
            return;
        }
        let function_ty = match self.overloaded_call_signature_slot_type(call_signatures) {
            Some(erased_ty) => erased_ty,
            None => self
                .ctx
                .krate
                .types
                .intern(Type::Function(signature.clone())),
        };
        let span = self.span(0, 0);
        fields.push(Field {
            name,
            ty: function_ty,
            visibility: Visibility::Public,
            optional: false,
            span,
        });
    }

    /// Return the erased variadic slot type for an *overloaded* callable interface.
    ///
    /// A callable interface may declare several call signatures of different
    /// arities:
    ///
    /// ```ts
    /// interface CurriedFunction2<T1, T2, R> {
    ///   (): CurriedFunction2<T1, T2, R>;
    ///   (t1: T1): CurriedFunction1<T2, R>;
    ///   (t1: T1, t2: T2): R;
    /// }
    /// ```
    ///
    /// The struct has exactly one `__smelt_call` slot, so no single concrete
    /// signature can store the value: which overload runs is decided by the
    /// *runtime* argument list, which is a genuine dynamic boundary, not a
    /// shape a concrete Rust `Fn` type could carry. Typing the slot from any one
    /// signature would make every call site adapt to that signature and silently
    /// discard the arguments the caller actually passed.
    ///
    /// So an overload set whose signatures are not all the same collapses to one
    /// erased-rest variadic signature `(...args: unknown[]) => unknown`, exactly
    /// as [`ModuleBuilder::type_annotation`] already collapses a *union* of
    /// differing function types — the same fact spelled a different way.
    /// The precise per-call type is not lost:
    /// `interface_call_signature_type_for_args` still selects the overload from
    /// the call's argument count and argument types, and the adapter coerces
    /// the erased value into it.
    ///
    /// Signatures that differ only in their parameter *types* need the erased
    /// slot for the same reason ones of differing arity do: overloads such as
    /// `(value: string): string; (value: number): number;` describe two
    /// incompatible Rust `Fn` types, and a slot typed from the first of them
    /// cannot store — or be called as — the second.
    ///
    /// Returns `None` when every overload has the identical shape, so a
    /// single-signature (or uniformly-shaped) callable interface keeps its
    /// precise concrete slot type and nothing is erased that need not be.
    /// An overload set whose signatures share one result is not erased either:
    /// it answers the merged concrete signature from
    /// `merged_overload_call_signature`, and only a set whose result differs
    /// per overload takes the erased variadic slot.
    pub(in crate::lowering) fn overloaded_call_signature_slot_type(
        &mut self,
        call_signatures: &[FunctionType],
    ) -> Option<smelt_hir::TypeId> {
        let mut shapes = call_signatures.iter().map(|signature| {
            (
                signature.params.clone(),
                signature.rest,
                signature.return_ty,
                signature.is_async,
            )
        });
        let first_shape = shapes.next()?;
        if !shapes.any(|shape| shape != first_shape) {
            return None;
        }
        // Overloads that share one result are one concrete signature whose
        // parameters accept every overload's arguments; only a set whose result
        // depends on the arguments needs the erased slot below. See
        // `decls::call_signature`.
        if let Some(merged) = self.merged_overload_call_signature(call_signatures) {
            return Some(self.ctx.krate.types.intern(Type::Function(merged)));
        }
        let item_ty = self.erase(ErasureReason::TypeLevel);
        let rest_list_ty = self.ctx.krate.types.intern(Type::List(item_ty));
        // not a new erasure: same overload-slot decision recorded for the rest item
        let return_ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        Some(self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest: Some(0),
            required_params: Some(0),
            ..FunctionType::new(vec![rest_list_ty], return_ty)
        })))
    }

    /// Lower TypeScript namespace declarations that contain exported type declarations.
    /// Since oxc 0.147 an identifier-named `namespace Foo {}` is a
    /// `TSNamespaceDeclaration` with a plain `BindingIdentifier` id and a
    /// non-optional body. A string-named ambient module (`declare module "x"`)
    /// is a separate `TSExternalModuleDeclaration` node
    /// ([`Self::interface_additions`]).
    pub(in crate::lowering) fn type_namespace_declaration(
        &mut self,
        module_decl: &oxc::ast::ast::TSNamespaceDeclaration<'_>,
    ) -> Result<Vec<smelt_hir::ItemId>, SmeltError> {
        self.types.push_namespace(module_decl.id.name.to_string());
        let result = self.type_namespace_body(&module_decl.body);
        self.types.pop_namespace();
        result
    }

    /// Lower type declarations from a namespace body.
    pub(in crate::lowering) fn type_namespace_body(
        &mut self,
        body: &TSNamespaceDeclarationBody<'_>,
    ) -> Result<Vec<smelt_hir::ItemId>, SmeltError> {
        match body {
            TSNamespaceDeclarationBody::TSNamespaceDeclaration(module_decl) => {
                self.type_namespace_declaration(module_decl)
            }
            TSNamespaceDeclarationBody::TSModuleBlock(block) => {
                let mut items = Vec::new();
                for statement in &block.body {
                    match statement {
                        Statement::TSTypeAliasDeclaration(alias) => {
                            items.push(self.type_alias_declaration(alias)?);
                        }
                        Statement::TSInterfaceDeclaration(interface) => {
                            items.push(self.interface_declaration(interface)?);
                        }
                        Statement::TSNamespaceDeclaration(module_decl) => {
                            items.extend(self.type_namespace_declaration(module_decl)?);
                        }
                        Statement::ExportDeclaration(export) => match &export.declaration {
                            Declaration::TSTypeAliasDeclaration(alias) => {
                                items.push(self.type_alias_declaration(alias)?);
                            }
                            Declaration::TSInterfaceDeclaration(interface) => {
                                items.push(self.interface_declaration(interface)?);
                            }
                            Declaration::TSNamespaceDeclaration(module_decl) => {
                                items.extend(self.type_namespace_declaration(module_decl)?);
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                }
                Ok(items)
            }
        }
    }

    // Continued in the next split builder file.
}

/// Structural members collected from a set of TypeScript type members.
///
/// A TypeScript interface body and a type literal's member list are the same
/// grammar (`TSSignature`), so one collection covers every spelling of a
/// structural type: an `interface` declaration, a `type X = { … }` alias, and
/// each object half of an intersection. Keeping the accumulators in one value
/// lets [`ModuleBuilder::lower_structural_members`] append to a partially
/// filled set (interface heritage first, then the declared members; one
/// intersection arm after another) without every caller threading five
/// separate vectors.
#[derive(Debug, Default, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it, outside this private module"
)]
pub(crate) struct StructuralMembers {
    /// Data fields in declaration order.
    pub(in crate::lowering) fields: Vec<Field>,
    /// Non-optional method signatures.
    pub(in crate::lowering) methods: Vec<MethodSig>,
    /// Call signatures making the type callable.
    pub(in crate::lowering) call_signatures: Vec<FunctionType>,
    /// Construct signatures (`new (): T`).
    pub(in crate::lowering) construct_signatures: Vec<FunctionType>,
    /// Value type of a string index signature, when declared.
    pub(in crate::lowering) index_value_ty: Option<smelt_hir::TypeId>,
    /// The dictionary of the properties without a name of their own
    /// ([`Interface::index`]).
    pub(in crate::lowering) index: Option<smelt_hir::TypeId>,
    /// Strict-JSON decode facts of the declared properties (see
    /// `ty::decode_facts`); a later declaration of the same name replaces an
    /// earlier one, as it does in `fields`.
    pub(in crate::lowering) decode_facts: Vec<smelt_hir::FieldDecodeFacts>,
}

impl StructuralMembers {
    /// Add those of another declaration of the same interface. Its signatures
    /// are tried before the ones already there, and a property both declare has
    /// one type.
    fn add(&mut self, other: &Self) {
        for field in &other.fields {
            if self.fields.iter().all(|known| known.name != field.name) {
                self.fields.push(field.clone());
            }
        }
        for facts in &other.decode_facts {
            if self
                .decode_facts
                .iter()
                .all(|known| known.name != facts.name)
            {
                self.decode_facts.push(facts.clone());
            }
        }
        self.methods.splice(0..0, other.methods.iter().cloned());
        self.call_signatures
            .splice(0..0, other.call_signatures.iter().cloned());
        self.construct_signatures
            .splice(0..0, other.construct_signatures.iter().cloned());
        self.index_value_ty = self.index_value_ty.or(other.index_value_ty);
        self.index = self.index.or(other.index);
    }
}

/// What a `declare module` block adds to one interface of another module.
#[derive(Debug, Clone)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it, outside this private module"
)]
pub(crate) struct InterfaceAddition {
    /// The members it declares.
    members: StructuralMembers,
    /// The interfaces it extends.
    extends: Vec<InterfaceHeritageRef>,
}

impl ModuleBuilder<'_> {
    /// Lower a list of TypeScript type members into structural members.
    ///
    /// This is the single implementation of "what does a member signature mean"
    /// shared by every structural spelling; see [`StructuralMembers`]. Members
    /// are appended to `members`, so heritage-derived fields already present are
    /// preserved and a later declaration of the same name wins in source order.
    pub(in crate::lowering) fn lower_structural_members(
        &mut self,
        signatures: &[TSSignature<'_>],
        members: &mut StructuralMembers,
    ) -> Result<(), SmeltError> {
        let StructuralMembers {
            fields,
            methods,
            call_signatures,
            construct_signatures,
            index_value_ty,
            index: declared_index,
            decode_facts,
        } = members;
        let own_methods_from = methods.len();
        let mut has_index = false;
        for sig in signatures {
            match sig {
                TSSignature::TSPropertySignature(prop) => {
                    // A computed property signature keeps its declared field
                    // when the key statically resolves (`[K]`, `[E.Member]`,
                    // `[Symbol.iterator]`); a genuinely dynamic key has no
                    // named field to record and is skipped.
                    if prop.computed && !self.is_resolvable_property_key(&prop.key) {
                        continue;
                    }
                    let ty = prop
                        .type_annotation
                        .as_ref()
                        .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                        .transpose()?
                        .ok_or_else(|| {
                            SmeltError::unsupported(
                                self.span(prop.span.start, prop.span.end),
                                "interface fields require explicit type annotations",
                            )
                        })?;
                    let optional = self.member_is_optional(prop);
                    let field_ty = if optional {
                        self.ctx
                            .krate
                            .types
                            .intern(Type::Optional(ty, smelt_hir::Absence::Undefined))
                    } else {
                        ty
                    };
                    let name = self.property_key_symbol(&prop.key)?;
                    if let Some(annotation) = &prop.type_annotation {
                        let facts =
                            self.field_decode_facts(name, optional, &annotation.type_annotation);
                        decode_facts.retain(|existing| existing.name != name);
                        decode_facts.push(facts);
                    }
                    fields.push(Field {
                        name,
                        ty: field_ty,
                        visibility: Visibility::Public,
                        optional,
                        span: self.span(prop.span.start, prop.span.end),
                    });
                }
                TSSignature::TSMethodSignature(method) => {
                    if method.computed && !self.is_resolvable_property_key(&method.key) {
                        return Err(SmeltError::unsupported(
                            self.span(method.span.start, method.span.end),
                            "dynamic computed interface methods are not lowered yet",
                        ));
                    }
                    let own = self.push_type_parameter_scope(method.type_parameters.as_deref())?;
                    let result = (|| {
                        let return_ty = method
                            .return_type
                            .as_ref()
                            .map(|annotation| self.answered_type(&annotation.type_annotation))
                            .transpose()?
                            .ok_or_else(|| {
                                SmeltError::unsupported(
                                    self.span(method.span.start, method.span.end),
                                    "interface methods require explicit return types",
                                )
                            })?;
                        let mut params = Vec::new();
                        for (index, param) in method.params.items.iter().enumerate() {
                            let ty = param
                                .type_annotation
                                .as_ref()
                                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                                .transpose()?
                                .ok_or_else(|| {
                                    SmeltError::unsupported(
                                        self.span(param.span.start, param.span.end),
                                        "interface method parameters require explicit types",
                                    )
                                })?;
                            // An optional parameter (`x?: T`) has the same
                            // `Optional<T>` ABI as an optional function-type
                            // parameter so under-application can pass a typed
                            // `None`. Recording it here keeps the callable
                            // method field's arity in sync with the
                            // `required_params` count below.
                            let ty = if param.optional {
                                self.ctx
                                    .krate
                                    .types
                                    .intern(Type::Optional(ty, smelt_hir::Absence::Undefined))
                            } else {
                                ty
                            };
                            let (param_name, param_span) =
                                if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                                    (
                                        self.intern_source_name(binding.name.as_str()),
                                        self.span(binding.span.start, binding.span.end),
                                    )
                                } else {
                                    (
                                        self.synthetic_param_symbol(index),
                                        self.span(param.span.start, param.span.end),
                                    )
                                };
                            params.push(ParamSig {
                                name: param_name,
                                ty,
                                span: param_span,
                            });
                        }
                        // A trailing rest parameter (`...args: T[]`) becomes
                        // the final `List<T>` slot; its index feeds the
                        // `rest` metadata so call lowering packs the tail
                        // instead of mistaking the array for a fixed param.
                        let mut rest_index = None;
                        if let Some(rest) = &method.params.rest {
                            let rest_ty = rest
                                .type_annotation
                                .as_ref()
                                .map(|annotation| {
                                    self.function_type_rest_param_to_hir(
                                        &annotation.type_annotation,
                                    )
                                })
                                .transpose()?
                                .ok_or_else(|| {
                                    SmeltError::unsupported(
                                        self.span(rest.span.start, rest.span.end),
                                        "interface method rest parameters require explicit array types",
                                    )
                                })?;
                            // The rest binding's own identifier is purely
                            // type-level in an interface method signature, so
                            // a synthetic slot name is sufficient for the
                            // generated callable field. A fixed-width tuple
                            // rest is fixed parameters (`lowering::tuple_rest`).
                            let span = self.span(rest.span.start, rest.span.end);
                            let slot_tys =
                                self.fixed_tuple_rest_elements(rest_ty).unwrap_or_else(|| {
                                    rest_index = Some(params.len());
                                    vec![rest_ty]
                                });
                            for slot_ty in slot_tys {
                                params.push(ParamSig {
                                    name: self.synthetic_param_symbol(params.len()),
                                    ty: slot_ty,
                                    span,
                                });
                            }
                        }
                        let required_params =
                            Self::formal_parameters_required_count(&method.params);
                        Ok((return_ty, params, rest_index, required_params))
                    })();
                    self.pop_type_parameter_scope();
                    let (return_ty, params, rest_index, required_params) = result?;
                    // A method that declares `this` runs on any object of that
                    // type (`target.get.call(instance)`), so it is a function
                    // the record holds and not a method of the record.
                    if method.optional || method.this_param.is_some() {
                        let param_tys = params.iter().map(|param| param.ty).collect::<Vec<_>>();
                        let mutable_params =
                            self.mutable_params_from_returned_tuple_state(&param_tys, return_ty);
                        let function_ty =
                            self.ctx.krate.types.intern(Type::Function(FunctionType {
                                rest: rest_index,
                                required_params: Some(required_params),
                                mutable_params,
                                is_async: matches!(
                                    self.ctx.krate.types.get(return_ty),
                                    Some(Type::Future(_))
                                ),
                                type_params: smelt_hir::own_params::listed(&own),
                                ..FunctionType::new(param_tys, return_ty)
                            }));
                        // An optional method may be absent, exactly as an
                        // optional property may: its field holds the function
                        // or nothing (`p.greet?.()`), so `{}` builds the record.
                        // A bare function slot had to be filled with a default
                        // callback the source never wrote, and `{}` could not
                        // build the record at all.
                        let field_ty = if method.optional {
                            self.ctx
                                .krate
                                .types
                                .intern(Type::Optional(function_ty, smelt_hir::Absence::Undefined))
                        } else {
                            function_ty
                        };
                        fields.push(Field {
                            name: self.property_key_symbol(&method.key)?,
                            ty: field_ty,
                            visibility: Visibility::Public,
                            optional: method.optional,
                            span: self.span(method.span.start, method.span.end),
                        });
                        continue;
                    }
                    methods.push(MethodSig {
                        name: self.property_key_symbol(&method.key)?,
                        type_params: smelt_hir::own_params::listed(&own),
                        params,
                        rest: rest_index,
                        required_params: Some(required_params),
                        return_ty,
                        visibility: Visibility::Public,
                        is_async: matches!(
                            self.ctx.krate.types.get(return_ty),
                            Some(Type::Future(_))
                        ),
                        span: self.span(method.span.start, method.span.end),
                    });
                }
                TSSignature::TSCallSignatureDeclaration(signature) => {
                    call_signatures.push(self.call_signature_to_hir(signature)?);
                }
                TSSignature::TSIndexSignature(_) => has_index = true,
                TSSignature::TSConstructSignatureDeclaration(signature) => {
                    // A construct signature `new (args): T` is, at runtime,
                    // an ordinary callable value: `new value(args)` invokes
                    // it to produce a `T`. Lower it to the same
                    // `FunctionType` a `new (args) => T` constructor-type
                    // annotation produces, so a reference to this interface
                    // can resolve to a typed constructor slot (a
                    // `Type::Function`) instead of an erased dictionary. Its
                    // own type parameters are scoped so generic construct
                    // signatures resolve their parameters.
                    let own =
                        self.push_type_parameter_scope(signature.type_parameters.as_deref())?;
                    let result = (|| {
                        let return_ty = signature
                            .return_type
                            .as_ref()
                            .map(|annotation| self.answered_type(&annotation.type_annotation))
                            .transpose()?
                            .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                        let mut params = Vec::new();
                        for param in &signature.params.items {
                            let ty = param
                                .type_annotation
                                .as_ref()
                                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                                .transpose()?
                                .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
                            params.push(ty);
                        }
                        Ok::<_, SmeltError>((return_ty, params))
                    })();
                    self.pop_type_parameter_scope();
                    let (return_ty, params) = result?;
                    construct_signatures.push(FunctionType {
                        mutable_params: self
                            .mutable_params_from_returned_tuple_state(&params, return_ty),
                        type_params: smelt_hir::own_params::listed(&own),
                        ..FunctionType::new(params, return_ty)
                    });
                }
            }
        }
        self.collapse_overloaded_methods(methods, own_methods_from);
        if has_index {
            let dictionary = self.index_signatures_dictionary(signatures)?;
            if let Some(Type::Dict(_, value)) = self.ctx.krate.types.get(dictionary) {
                *index_value_ty = Some(*value);
            }
            if !Self::admits_an_array(signatures) {
                *declared_index = Some(dictionary);
            }
        }
        Ok(())
    }

    /// Give each method these signatures declare more than once (an overload
    /// set: ts-pattern's `Match.with(pattern, handler)`, `with(p1, p2,
    /// handler)`, `with(...args)`) ONE member: the variadic erased callable
    /// `(...args: unknown[]) => unknown`.
    ///
    /// A struct has one field per name, and keeping only the first overload
    /// gave every call the first overload's arity: `.with(p1, p2, handler)`
    /// passed `p2` as the handler, whose conversion silently became a default
    /// callback, so the arm never matched. The value behind the member is a
    /// single function that accepts every overload's arguments (`with(...args:
    /// any[])` in ts-pattern); the variadic signature is the one Rust can
    /// state for it, each call packs its arguments, and the result converts to
    /// the type the call site's overload gives it. Overloads of one arity and
    /// identical parameter types keep the first, as before.
    fn collapse_overloaded_methods(&mut self, methods: &mut Vec<MethodSig>, from: usize) {
        let mut index = from;
        while index < methods.len() {
            let Some(name) = methods.get(index).map(|method| method.name) else {
                break;
            };
            let same: Vec<usize> = (index..methods.len())
                .filter(|other| {
                    methods
                        .get(*other)
                        .is_some_and(|method| method.name == name)
                })
                .collect();
            let shape = |method: &MethodSig| {
                (
                    method
                        .params
                        .iter()
                        .map(|param| param.ty)
                        .collect::<Vec<_>>(),
                    method.rest,
                )
            };
            let differs = same.len() > 1
                && same.iter().skip(1).any(|other| {
                    methods
                        .get(*other)
                        .zip(methods.get(index))
                        .is_some_and(|(other, first)| shape(other) != shape(first))
                });
            if differs {
                let erased = self.erase_with(ErasureReason::DynamicOperator, "overloaded method");
                let rest_ty = self.ctx.krate.types.intern(Type::List(erased));
                let span = methods.get(index).map(|method| method.span);
                for other in same.iter().skip(1).rev() {
                    methods.remove(*other);
                }
                if let (Some(method), Some(span)) = (methods.get_mut(index), span) {
                    method.params = vec![ParamSig {
                        name: self.synthetic_param_symbol(0),
                        ty: rest_ty,
                        span,
                    }];
                    method.rest = Some(0);
                    method.required_params = Some(0);
                    method.return_ty = erased;
                    method.is_async = false;
                }
            }
            index += 1;
        }
    }
}
