//! Class methods and statics: method signatures, abstract method signatures,
//! static fields and static functions, and the lowered method items.

use super::classes::ClassFieldInit;
use crate::SmeltError;
use crate::lowering::arguments_forwarding::ARGUMENTS_LIST_NAME;
use crate::lowering::js_text::js_str_literal;
use crate::lowering::param_prelude::BoundParam;
use crate::lowering::state::class_registry::StaticAccessorSig;
use crate::lowering::state::fn_ctx::BodyKind;
use crate::lowering::state::local_scope::ScopeGroups;
use crate::lowering::support::visibility;
use crate::lowering::{ModuleBuilder, RestParam};
use oxc::ast::ast::{
    BindingPattern, ClassElement, Expression, MethodDefinitionKind, MethodDefinitionType,
    PropertyKey,
};
use oxc::span::GetSpan;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprKind, Field, Function, FunctionOwner, Item, Literal, LocalDecl,
    MethodSig, Param, ParamSig, Span, Type, Visibility,
};

impl ModuleBuilder<'_> {
    /// Collect class method signatures before lowering method bodies.
    ///
    /// The final class item is emitted after method bodies are lowered, so
    /// same-class calls need this metadata to resolve return types during the
    /// class lowering pass. The collected signatures are metadata only; method
    /// bodies still lower into regular HIR function items.
    pub(in crate::lowering) fn class_method_signatures(
        &mut self,
        elements: &[ClassElement<'_>],
    ) -> Result<Vec<MethodSig>, SmeltError> {
        let mut methods = Vec::new();
        for element in elements {
            let ClassElement::MethodDefinition(method) = element else {
                continue;
            };
            if method.kind != MethodDefinitionKind::Method || method.r#static {
                continue;
            }
            methods.push(
                self.method_signature_in_class(|class| class.abstract_class_method_sig(method))?,
            );
        }
        Ok(methods)
    }

    /// The signatures of the non-generic static methods among `elements`,
    /// published while the class lowers so its own bodies can call them
    /// through the class name (`ClassRegistry::static_method_in_flight`).
    pub(in crate::lowering) fn class_static_method_signatures(
        &mut self,
        elements: &[ClassElement<'_>],
    ) -> Result<Vec<MethodSig>, SmeltError> {
        let mut methods = Vec::new();
        for element in elements {
            let ClassElement::MethodDefinition(method) = element else {
                continue;
            };
            if method.kind != MethodDefinitionKind::Method
                || !method.r#static
                || method.value.body.is_none()
                || method.value.type_parameters.is_some()
                || method.value.this_param.is_some()
            {
                continue;
            }
            methods.push(self.abstract_class_method_sig(method)?);
        }
        Ok(methods)
    }

    /// The static getters and setters among `elements`, published with
    /// [`Self::class_static_method_signatures`] so the class's own bodies
    /// read and write them (`ModuleBuilder::static_accessor`).
    pub(in crate::lowering) fn class_static_accessor_signatures(
        &mut self,
        elements: &[ClassElement<'_>],
    ) -> Result<Vec<StaticAccessorSig>, SmeltError> {
        let mut accessors = Vec::new();
        for element in elements {
            let ClassElement::MethodDefinition(method) = element else {
                continue;
            };
            let Some(prefix) = accessor_prefix(method.kind) else {
                continue;
            };
            if !method.r#static || method.computed || method.value.body.is_none() {
                continue;
            }
            let mut sig = self.abstract_class_method_sig(method)?;
            let key = sig.name;
            sig.name = self.accessor_method_name(prefix, key);
            accessors.push(StaticAccessorSig { key, prefix, sig });
        }
        Ok(accessors)
    }

    /// Adds the getter or setter `method`, lowered as `item`, to `descriptors`: a
    /// read of the property calls the one, a write the other, and a property with
    /// both is one descriptor, whichever the class body has first. Nothing for any
    /// other method.
    pub(in crate::lowering) fn describe_accessor(
        &mut self,
        descriptors: &mut Vec<smelt_hir::Descriptor>,
        method: &oxc::ast::ast::MethodDefinition<'_>,
        item: smelt_hir::ItemId,
    ) -> Result<(), SmeltError> {
        let is_getter = match method.kind {
            MethodDefinitionKind::Get => true,
            MethodDefinitionKind::Set => false,
            MethodDefinitionKind::Constructor | MethodDefinitionKind::Method => return Ok(()),
        };
        let name = self.property_key_symbol(&method.key)?;
        let ty = if !is_getter {
            self.setter_value_type(method)?
        } else if let Some(annotation) = &method.value.return_type {
            self.property_type_in_class(name, |this| {
                this.ts_type_to_hir(&annotation.type_annotation)
            })?
        } else {
            // Erased only where the getter has no type: `Unknown` in the type table
            // changes what the whole crate emits.
            self.property_type_in_class(name, |this| {
                Ok::<_, SmeltError>(
                    this.checker_method_return_type(method)
                        .unwrap_or_else(|| this.erase(ErasureReason::MissingAnnotation)),
                )
            })?
        };
        let known = descriptors.iter().position(|own| own.name == name);
        let index = known.unwrap_or_else(|| {
            descriptors.push(smelt_hir::Descriptor {
                name,
                // Nothing reads a property that has only a setter through this.
                read_ty: ty,
                write_ty: None,
                getter: None,
                setter: None,
                data_descriptor: false,
                is_static: false,
                value_fields: Vec::new(),
            });
            descriptors.len().saturating_sub(1)
        });
        if let Some(descriptor) = descriptors.get_mut(index) {
            if is_getter {
                descriptor.read_ty = ty;
                descriptor.getter = Some(item);
            } else {
                descriptor.write_ty = Some(ty);
                descriptor.setter = Some(item);
            }
        }
        Ok(())
    }

    /// The name of the method that the accessor half `prefix` of `key` is.
    fn accessor_method_name(&mut self, prefix: &str, key: smelt_hir::Symbol) -> smelt_hir::Symbol {
        let rendered = self.ctx.krate.symbols.get(key).unwrap_or("accessor");
        let name = smelt_hir::SynthesizedName::new(format!("{prefix}{rendered}"));
        // An untyped read finds the property by the name the source gives it.
        let written = (self.ctx.krate.names.get(key)).map(|key| format!("{prefix}{key}"));
        let symbol = self.ctx.krate.symbols.intern_synthesized(&name);
        if let Some(written) = written {
            self.ctx.krate.names.record(symbol, &written);
        }
        symbol
    }

    /// The instance methods among `elements` that declare their own type
    /// parameters and have a body (`map<U>(f: (x: T) => U): U[] { .. }`), or
    /// are abstract (lowered with a throwing body, see `class_function_impl`).
    pub(in crate::lowering) fn generic_method_names(
        &mut self,
        elements: &[ClassElement<'_>],
    ) -> Result<std::collections::HashSet<smelt_hir::Symbol>, SmeltError> {
        let mut names = std::collections::HashSet::new();
        for element in elements {
            let ClassElement::MethodDefinition(method) = element else {
                continue;
            };
            if method.kind != MethodDefinitionKind::Method
                || method.r#static
                || (method.value.body.is_none() && !Self::abstract_method_lowers_as_method(method))
                || method.value.type_parameters.is_none()
            {
                continue;
            }
            names.insert(self.property_key_symbol(&method.key)?);
        }
        Ok(names)
    }

    /// The type a setter takes: its one parameter's annotation, or what
    /// TypeScript infers for it from the getter beside it.
    pub(in crate::lowering) fn setter_value_type(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let Some(value) = method.value.params.items.first() else {
            return Ok(self.erase(ErasureReason::MissingAnnotation));
        };
        if let Some(annotation) = &value.type_annotation {
            return self.ts_type_to_hir(&annotation.type_annotation);
        }
        let span = value.pattern.span();
        Ok(self
            .checker_binding_type(span.start, span.end)
            .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation)))
    }

    /// Whether an ABSTRACT method is lowered as a method with a throwing body
    /// that its implementations override, rather than as a virtual slot (a
    /// stored callable each subclass fills).
    ///
    /// An abstract `get`/`set` does: a read or write of the property is a call
    /// of its accessor, which the class handle dispatches to the subclass's.
    ///
    /// Of the methods, only one with an UNCONSTRAINED own type parameter (`map<U>`): a
    /// stored `Rc<dyn Fn>` cannot be generic, so no slot can hold it, and the
    /// polymorphic class handle dispatches the call to the override with the
    /// parameter kept. A method whose own parameters are all constrained
    /// (`set<D extends Date>`) is fixed at its bounds and stays a slot, which
    /// reaches the subclass's implementation whatever the class's layout:
    /// a hierarchy whose subclasses fix the base's type parameters
    /// (`YearParser extends Parser<number>`) has no polymorphic handle to
    /// dispatch through, so a throwing method there was all a call reached.
    pub(in crate::lowering) fn abstract_method_lowers_as_method(
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> bool {
        method.r#type == MethodDefinitionType::TSAbstractMethodDefinition
            && match method.kind {
                MethodDefinitionKind::Get | MethodDefinitionKind::Set => true,
                MethodDefinitionKind::Constructor => false,
                MethodDefinitionKind::Method => {
                    method.value.type_parameters.as_ref().is_some_and(|params| {
                        params.params.iter().any(|param| param.constraint.is_none())
                    })
                }
            }
    }

    /// Return whether a bodyless class overload has a matching runtime method.
    ///
    /// Matching includes the static/instance side, method kind, and fully
    /// resolved property-key symbol. An unmatched ambient method remains a
    /// named blocker instead of being silently discarded.
    pub(super) fn class_method_has_implementation(
        &mut self,
        elements: &[ClassElement<'_>],
        declaration: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<bool, SmeltError> {
        let declaration_name = self.property_key_symbol(&declaration.key)?;
        for element in elements {
            let ClassElement::MethodDefinition(candidate) = element else {
                continue;
            };
            if candidate.value.body.is_none()
                || candidate.r#static != declaration.r#static
                || candidate.kind != declaration.kind
            {
                continue;
            }
            if self.property_key_symbol(&candidate.key)? == declaration_name {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Lower an abstract TypeScript method declaration to a HIR method signature.
    pub(in crate::lowering) fn abstract_class_method_sig(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<MethodSig, SmeltError> {
        if method.value.this_param.is_some() {
            return Err(SmeltError::unsupported(
                self.span(method.span.start, method.span.end),
                "this-parameter abstract methods are not lowered yet",
            ));
        }
        self.with_method_type_parameter_scope(method.value.type_parameters.as_deref(), |this, _| {
            this.abstract_class_method_sig_in_scope(method)
        })
    }

    /// The type of what `method`, annotated `annotation`, answers. A `void` method can
    /// be overridden by one that answers a value, which a call of it then gives
    /// ([`Self::answered_type`]).
    fn method_return_annotation_type(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
        annotation: &oxc::ast::ast::TSType<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        if matches!(annotation, oxc::ast::ast::TSType::TSVoidKeyword(_))
            && method.kind == MethodDefinitionKind::Method
            && !method.r#static
        {
            return self.answered_type(annotation);
        }
        self.function_return_annotation_type(&method.value, annotation)
    }

    /// The declared or inferred return type of a class method's signature.
    fn method_signature_return_type(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let declared = method
            .value
            .return_type
            .as_ref()
            .map(|annotation| {
                self.method_return_annotation_type(method, &annotation.type_annotation)
            })
            .transpose()?;
        Ok(declared
            .or_else(|| self.checker_method_return_type(method))
            .unwrap_or_else(|| {
                let unknown = self.erase(ErasureReason::MissingAnnotation);
                if method.value.r#async {
                    self.ctx.krate.types.intern(Type::Future(unknown))
                } else {
                    unknown
                }
            }))
    }

    /// [`Self::abstract_class_method_sig`] with the method's type parameters
    /// already in scope.
    fn abstract_class_method_sig_in_scope(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<MethodSig, SmeltError> {
        let return_ty = self.method_signature_return_type(method)?;
        // A method that reads `arguments` takes the list it was called with,
        // as its item does.
        if let Some(list_ty) = self.arguments_list_type(&method.value) {
            let name = self.intern_synthesized_name(ARGUMENTS_LIST_NAME);
            let span = self.span(method.value.params.span.start, method.value.params.span.end);
            return Ok(MethodSig {
                name: self.property_key_symbol(&method.key)?,
                type_params: Vec::new(),
                params: vec![ParamSig {
                    name,
                    ty: list_ty,
                    span,
                }],
                rest: Some(0),
                required_params: None,
                return_ty,
                visibility: visibility(method.accessibility),
                is_async: matches!(self.ctx.krate.types.get(return_ty), Some(Type::Future(_))),
                span: self.span(method.span.start, method.span.end),
            });
        }
        let mut params = Vec::new();
        for (index, param) in method.value.params.items.iter().enumerate() {
            let ty = param
                .type_annotation
                .as_ref()
                .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                .transpose()?
                .or_else(|| {
                    param.initializer.as_ref().and_then(|initializer| {
                        self.declared_initializer_type(initializer, param.pattern.span())
                            .ok()
                    })
                })
                .or_else(|| self.contextual_parameter_type(param))
                .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation));
            let ty = self.presence_widened_param_type(param, ty);
            // The parameter as a caller passes it, which is the method item's
            // ABI: `x?: T`, and a default other than the type's zero value,
            // take `T | undefined` (see `class_function_impl`). The signature
            // is the type of a value read of the method (`const f = c.m`),
            // whose calls may omit the argument.
            let omittable = param.optional || self.parameter_default(param, ty).is_some();
            let ty = if omittable {
                smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty)
            } else {
                ty
            };
            let (name, span) = if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                (
                    self.intern_source_name(binding.name.as_str()),
                    self.span(binding.span.start, binding.span.end),
                )
            } else {
                (
                    self.intern_source_name(&format!("__param{index}")),
                    self.span(param.span.start, param.span.end),
                )
            };
            params.push(ParamSig { name, ty, span });
        }
        // The rest parameter is the last signature parameter, as it is in the
        // method's own item.
        let rest = match method.value.params.rest.as_ref() {
            Some(rest) => {
                let declared = rest
                    .type_annotation
                    .as_ref()
                    .map(|annotation| self.ts_type_to_hir(&annotation.type_annotation))
                    .transpose()?
                    .unwrap_or_else(|| {
                        let item = self.erase(ErasureReason::MissingAnnotation);
                        self.ctx.krate.types.intern(Type::List(item))
                    });
                let name_text = match &rest.rest.argument {
                    BindingPattern::BindingIdentifier(binding) => binding.name.as_str().to_owned(),
                    _ => "__rest".to_owned(),
                };
                let span = self.span(rest.span.start, rest.span.end);
                // A fixed-width tuple rest is fixed parameters, named as the
                // method body names them (`lowering::tuple_rest`).
                if let Some(elements) = self.fixed_tuple_rest_elements(declared) {
                    for (index, ty) in elements.into_iter().enumerate() {
                        let name = self.intern_source_name(&format!("{name_text}__{index}"));
                        params.push(ParamSig { name, ty, span });
                    }
                    None
                } else {
                    let (ty, _) = self.rest_param_array_type(declared)?;
                    let name = self.intern_source_name(&name_text);
                    params.push(ParamSig { name, ty, span });
                    Some(params.len() - 1)
                }
            }
            None => None,
        };
        let sig = MethodSig {
            name: self.property_key_symbol(&method.key)?,
            type_params: Vec::new(),
            params,
            rest,
            required_params: None,
            return_ty,
            visibility: visibility(method.accessibility),
            is_async: matches!(self.ctx.krate.types.get(return_ty), Some(Type::Future(_))),
            span: self.span(method.span.start, method.span.end),
        };
        Ok(sig)
    }

    /// Lower a `static NAME: T = <literal>` class field to a static field.
    ///
    /// Returns `None` when the initializer is missing or is not a concrete
    /// literal, and when a later write can store a value the literal's type does
    /// not hold (`static size: number | string = 1`): the caller gives those
    /// storage of the declared type. The field's type is the literal's. It is resolvable via `Class.NAME` and lowers to
    /// a receiver-free associated accessor in Rust codegen.
    pub(in crate::lowering) fn class_static_field(
        &mut self,
        property: &oxc::ast::ast::PropertyDefinition<'_>,
    ) -> Result<Option<smelt_hir::StaticField>, SmeltError> {
        let name = self.property_key_symbol(&property.key)?;
        let Some(value_expr) = &property.value else {
            return Ok(None);
        };
        // The field type is taken from the materialized literal so the emitted
        // accessor return type always matches the concrete value's Rust type.
        let Some((literal, ty)) = self.static_field_literal(value_expr)? else {
            return Ok(None);
        };
        if !property.readonly && self.static_declared_wider(property, ty)? {
            return Ok(None);
        }
        // See the instance-field comment above: `#name` is a private *name*
        // (never an own property), while `private`/`protected` is compile-time only.
        let visibility = if matches!(&property.key, PropertyKey::PrivateIdentifier(_)) {
            Visibility::Hidden
        } else {
            visibility(property.accessibility)
        };
        Ok(Some(smelt_hir::StaticField {
            name,
            ty,
            visibility,
            value: Some(literal),
            mutable: !property.readonly,
            storage: None,
            span: self.span(property.span.start, property.span.end),
            inherited: None,
        }))
    }

    /// Whether the static `property` is annotated with a type other than
    /// `literal`, the type of its literal initializer.
    fn static_declared_wider(
        &mut self,
        property: &oxc::ast::ast::PropertyDefinition<'_>,
        literal: smelt_hir::TypeId,
    ) -> Result<bool, SmeltError> {
        let Some(annotation) = &property.type_annotation else {
            return Ok(false);
        };
        // Only asked here: the field that gets the type records its erasures.
        let records_before = self.ctx.krate.erasures.len();
        let declared = self.ts_type_to_hir(&annotation.type_annotation);
        self.ctx.krate.erasures.truncate(records_before);
        Ok(declared? != literal)
    }

    /// Declare a `static NAME[: T] = <expression>` whose initializer is not a
    /// literal: a field with no folded `value`, whose live storage the class
    /// lowering creates and whose initializer runs once, at class-definition
    /// time ([`Self::lower_static_field_initializer`]).
    ///
    /// The field's type is the most precise one known before the class
    /// exists: the annotation; else the type TypeScript gave the declared
    /// property (`static cache = new Map<string, number>()` is
    /// `Map<string, number>`); else the type of the initializer lowered on
    /// its own. The last one is only a fallback for a program the checker did
    /// not see: there the initializer cannot read the class it is declared in
    /// yet, so such an initializer needs an annotation.
    pub(in crate::lowering) fn class_static_expression_field(
        &mut self,
        class_text: &str,
        property: &oxc::ast::ast::PropertyDefinition<'_>,
        value: &Expression<'_>,
    ) -> Result<smelt_hir::StaticField, SmeltError> {
        let name = self.property_key_symbol(&property.key)?;
        let key_span = property.key.span();
        let ty = if let Some(annotation) = &property.type_annotation {
            self.ts_type_to_hir(&annotation.type_annotation)?
        } else if let Some(ty) = self
            .decorated_slot_type(&property.key)
            .or_else(|| self.checker_binding_type(key_span.start, key_span.end))
        {
            ty
        } else {
            let span = self.span(value.span().start, value.span().end);
            let saved = self.static_initializer_class.replace(class_text.to_owned());
            let ctx = self.nested_fn_ctx(BodyKind::Method, false, None);
            let lowered = self.with_nested_body(ctx, ScopeGroups::MEMBER_BODY, |this, _| {
                let mut scratch = Body::new(None, span);
                this.expression(value, &mut scratch)
                    .map(|expr| Self::expr_ty(&scratch, expr))
            });
            self.static_initializer_class = saved;
            lowered?
        };
        let visibility = if matches!(&property.key, PropertyKey::PrivateIdentifier(_)) {
            Visibility::Hidden
        } else {
            visibility(property.accessibility)
        };
        Ok(smelt_hir::StaticField {
            name,
            ty,
            visibility,
            value: None,
            mutable: !property.readonly,
            storage: None,
            span: self.span(property.span.start, property.span.end),
            inherited: None,
        })
    }

    /// Declare a `static NAME: T;` (or `static NAME?: T;`) with no
    /// initializer: live storage of `T | undefined` that starts at
    /// `undefined`.
    ///
    /// JavaScript defines the property when the class definition runs and
    /// gives it `undefined`, whatever the annotation says (TypeScript does not
    /// check definite assignment of statics), so a read before the first
    /// write is `undefined` and `typeof` of it is `"undefined"`. The storage
    /// type is therefore the declared type widened with `undefined`
    /// (`Option<T>` in Rust), never an erased value: the declared type stays
    /// the payload, and every read is typed `T | undefined`. The declared type
    /// is the annotation, else the type TypeScript gave the property, else
    /// (`static x;`, which is `any`) an erased value.
    ///
    /// Also answers whether the declared type hides that `undefined`: `true`
    /// for `static x: number;`, `false` for `static x?: number;`,
    /// `static x: number | undefined;` or an erased/generic type, which
    /// already represent `undefined` themselves.
    pub(in crate::lowering) fn class_uninitialized_static_field(
        &mut self,
        property: &oxc::ast::ast::PropertyDefinition<'_>,
    ) -> Result<(smelt_hir::StaticField, bool), SmeltError> {
        let name = self.property_key_symbol(&property.key)?;
        let key_span = property.key.span();
        let declared = if let Some(annotation) = &property.type_annotation {
            self.ts_type_to_hir(&annotation.type_annotation)?
        } else if let Some(ty) = self.checker_binding_type(key_span.start, key_span.end) {
            ty
        } else {
            self.erase(ErasureReason::MissingAnnotation)
        };
        let hides_undefined = !property.optional
            && !self.is_nullishable_type(declared)
            && !matches!(
                self.ctx.krate.types.get(declared),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_))
            );
        let ty = self.field_type_with_optional(declared, true);
        let visibility = if matches!(&property.key, PropertyKey::PrivateIdentifier(_)) {
            Visibility::Hidden
        } else {
            visibility(property.accessibility)
        };
        Ok((
            smelt_hir::StaticField {
                name,
                ty,
                visibility,
                value: None,
                mutable: !property.readonly,
                storage: None,
                span: self.span(property.span.start, property.span.end),
                inherited: None,
            },
            hides_undefined,
        ))
    }

    /// Lower the initializer of class `class_item`'s static field `field`
    /// into its storage's lazy initializer.
    ///
    /// Runs once the class is registered, so the initializer can read the
    /// class's statics and call its static methods (`Box.count + 1`,
    /// `Box.make()`), and `this` in it is the class itself
    /// (`ModuleBuilder::static_initializer_class`). The body is a nested
    /// method-like body with no enclosing local in scope: it becomes its own
    /// function item. It runs when the class definition is evaluated, in
    /// source order ([`Self::touch_class_static_initializers`]).
    pub(in crate::lowering) fn lower_static_field_initializer(
        &mut self,
        class_text: &str,
        class_item: smelt_hir::ItemId,
        field: smelt_hir::Symbol,
        value: &Expression<'_>,
    ) -> Result<(), SmeltError> {
        let Item::Class(class) = self.item_ref(class_item) else {
            return Ok(());
        };
        let Some((storage, ty, span)) = class
            .static_fields
            .iter()
            .find(|static_field| static_field.name == field)
            .and_then(|static_field| {
                static_field
                    .storage
                    .map(|item| (item, static_field.ty, static_field.span))
            })
        else {
            return Ok(());
        };
        let field_text = crate::lowering::support::source_spelling(&self.ctx.krate, field)
            .unwrap_or_default()
            .to_owned();
        // A class declared in a function body is still ONE class item, whose
        // statics are one storage for the program (as its literal statics
        // are): the initializer runs at the first definition and cannot read
        // the enclosing function's locals, which the note says.
        let nested = self.classes.in_body();
        let saved_static = self.static_initializer_class.replace(class_text.to_owned());
        let saved_class = self.current_class.replace(class_text.to_owned());
        let ctx = self.nested_fn_ctx(BodyKind::Method, false, Some(ty));
        let lowered = self.with_nested_body(ctx, ScopeGroups::MEMBER_BODY, |this, _| {
            let mut init_body = Body::new(None, span);
            let value = this.expression_with_hint(value, &mut init_body, Some(ty))?;
            init_body.push_stmt(smelt_hir::Stmt::Return(Some(value)));
            Ok::<_, SmeltError>(init_body)
        });
        self.current_class = saved_class;
        self.static_initializer_class = saved_static;
        let init_body = lowered.map_err(|mut error| {
            if nested && error.category == smelt_stdlib::DiagnosticCategory::UnresolvedReference && error.note.is_none() {
                error.note = Some(
                    "a static field initializer of a class declared inside a function is evaluated once, \
                     apart from the function's frames, so it cannot read the function's locals"
                        .to_owned(),
                );
            }
            error
        })?;
        self.install_global_initializer(
            storage,
            &format!("{class_text}_{field_text}"),
            init_body,
            ty,
            span,
        );
        Ok(())
    }

    /// Evaluate class `class_item`'s expression-initialized static fields
    /// where the class definition is, in declaration order.
    ///
    /// Each one's storage is a lazy cell, which would otherwise initialize on
    /// first access: an initializer's side effects (`static n = log("n")`)
    /// would move to wherever the class is first used, or never happen.
    /// JavaScript runs them once when the class definition is evaluated, so a
    /// unit-typed read of each cell is placed there (the same touch a module
    /// binding gets, `ModuleBuilder::force_module_slot_init`). A field whose
    /// initializer reads an earlier static initializes that one first, which
    /// is the order the touches already impose.
    ///
    /// A field with a literal is stored again after any of them, since that code
    /// may have written it: `static { add(C); } static count = 1` leaves 1.
    pub(in crate::lowering) fn touch_class_static_initializers(
        &mut self,
        class_item: smelt_hir::ItemId,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) {
        let Item::Class(class) = self.item_ref(class_item) else {
            return;
        };
        let mut touched = class
            .static_fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.inherited.is_none())
            .filter_map(|(place, field)| {
                let after_fields = place.saturating_add(1);
                (field.storage).map(|item| (after_fields, item, field.span))
            })
            .filter(|(_, item, _)| {
                matches!(
                    self.item_ref(*item),
                    Item::MutableGlobal(global)
                        if !matches!(global.init, smelt_hir::MutableGlobalInit::Pending)
                )
            })
            .collect::<Vec<_>>();
        // The class's `static { .. }` blocks run in source order with the
        // field initializers (ECMA-262 `ClassDefinitionEvaluation` walks the
        // static elements in order): `static a = 1; static { .. } static b`.
        if let Some(blocks) = self.class_static_blocks.get(&class_item) {
            let run = blocks
                .iter()
                .map(|slot| (slot.after_fields, slot.item, slot.span));
            touched.extend(run);
            touched.sort_by_key(|(after_fields, ..)| *after_fields);
        }
        // Typed UNIT: a unit-typed `GlobalGet` is a bare touch of the cell.
        let unit = self.ctx.krate.types.intern(Type::UNDEFINED);
        let mut ran_code = false;
        for (_, item, span) in touched {
            let stored = self.literal_of_global(item);
            let (kind, ty) = match stored {
                None => {
                    ran_code = true;
                    (ExprKind::GlobalGet { item }, unit)
                }
                // The cell is made with its literal. The code before it may have
                // written the field, which the class then defines afresh.
                Some((literal, literal_ty, ty)) if ran_code => {
                    let value = body.push_expr(Expr {
                        kind: ExprKind::Literal(literal),
                        ty: literal_ty,
                        span,
                    });
                    (ExprKind::GlobalSet { item, value }, ty)
                }
                Some(_) => continue,
            };
            let step = body.push_expr(Expr { kind, ty, span });
            body.push_stmt_to_block(block, smelt_hir::Stmt::Expr(step));
        }
    }

    /// The literal the global `item` is made with, the literal's type and the
    /// global's; `None` where making it runs an expression.
    fn literal_of_global(
        &mut self,
        item: smelt_hir::ItemId,
    ) -> Option<(Literal, smelt_hir::TypeId, smelt_hir::TypeId)> {
        let Item::MutableGlobal(global) = self.item_ref(item) else {
            return None;
        };
        let ty = global.ty;
        match &global.init {
            smelt_hir::MutableGlobalInit::Literal(literal) => {
                let literal = literal.clone();
                let own = match &literal {
                    Literal::String(_) => self.ctx.krate.types.intern(Type::String),
                    Literal::Float(_) => self.ctx.krate.types.intern(Type::Float),
                    Literal::Bool(_) => self.ctx.krate.types.intern(Type::Bool),
                    Literal::Undefined => self.ctx.krate.types.intern(Type::UNDEFINED),
                    _ => ty,
                };
                Some((literal, own, ty))
            }
            // A literal of a wider type (`static title: string | undefined = "t"`).
            smelt_hir::MutableGlobalInit::Initializer(initializer) => {
                let Item::Function(function) = self.item_ref(*initializer) else {
                    return None;
                };
                let body = usize::try_from(function.body?.0).ok()?;
                let [value] = self.ctx.krate.bodies.get(body)?.exprs.as_slice() else {
                    return None;
                };
                let ExprKind::Literal(literal) = &value.kind else {
                    return None;
                };
                Some((literal.clone(), value.ty, ty))
            }
            smelt_hir::MutableGlobalInit::Pending => None,
        }
    }

    /// Lower class `class_item`'s `static { .. }` blocks.
    ///
    /// JavaScript runs each block once, when the class definition is
    /// evaluated, in source order with the static field initializers, with
    /// `this` bound to the class (ECMA-262 `ClassStaticBlockDefinition`). Each
    /// block becomes a unit-typed module slot whose initializer is the block
    /// body, lowered like a static field initializer (a nested method-like
    /// body where `this` is the class, `ModuleBuilder::static_initializer_class`,
    /// and private names of the class resolve); the class definition touches
    /// the slot (`Self::touch_class_static_initializers`), so the block runs
    /// exactly once, there. A `var`/`let` inside the block is local to it, as
    /// the block is its own function scope.
    pub(in crate::lowering) fn lower_static_blocks(
        &mut self,
        class_text: &str,
        class_item: smelt_hir::ItemId,
        blocks: &[(usize, &oxc::ast::ast::StaticBlock<'_>)],
    ) -> Result<(), SmeltError> {
        if blocks.is_empty() {
            return Ok(());
        }
        let unit = self.ctx.krate.types.intern(Type::UNDEFINED);
        let mut slots = Vec::with_capacity(blocks.len());
        for (index, (after_fields, block)) in blocks.iter().enumerate() {
            let span = self.span(block.span.start, block.span.end);
            let symbol =
                self.intern_synthesized_name(&format!("{class_text}_static_block_{index}"));
            let storage =
                self.ctx
                    .krate
                    .push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                        name: symbol,
                        ty: unit,
                        init: smelt_hir::MutableGlobalInit::Pending,
                        visibility: Visibility::Public,
                        span,
                    }));
            let saved_static = self.static_initializer_class.replace(class_text.to_owned());
            let saved_class = self.current_class.replace(class_text.to_owned());
            let ctx = self.nested_fn_ctx(BodyKind::Method, false, Some(unit));
            let lowered = self.with_nested_body(ctx, ScopeGroups::MEMBER_BODY, |this, _| {
                let mut init_body = Body::new(None, span);
                this.predeclare_body(&block.body, &mut init_body)?;
                for statement in crate::lowering::hoisting::hoisted_statements(&block.body) {
                    this.statement(statement, &mut init_body)?;
                }
                Ok::<_, SmeltError>(init_body)
            });
            self.current_class = saved_class;
            self.static_initializer_class = saved_static;
            let init_body = lowered?;
            self.install_global_initializer(
                storage,
                &format!("{class_text}_static_block_{index}"),
                init_body,
                unit,
                span,
            );
            slots.push(crate::lowering::StaticBlockSlot {
                after_fields: *after_fields,
                span,
                item: storage,
            });
        }
        self.class_static_blocks.insert(class_item, slots);
        Ok(())
    }

    /// Convert a static-field initializer expression to a concrete literal and
    /// its inferred type.
    ///
    /// Numeric literals lower to `Float`, mirroring JavaScript's single `number`
    /// type (TypeScript has no `int` spelling), so an annotated `number` static
    /// and its value agree. Returns `None` when the expression is not a
    /// supported literal form.
    fn static_field_literal(
        &mut self,
        expr: &Expression<'_>,
    ) -> Result<Option<(Literal, smelt_hir::TypeId)>, SmeltError> {
        let pair = match expr {
            Expression::StringLiteral(literal) => (
                js_str_literal(literal.value),
                self.ctx.krate.types.intern(Type::String),
            ),
            Expression::BooleanLiteral(literal) => (
                Literal::Bool(literal.value),
                self.ctx.krate.types.intern(Type::Bool),
            ),
            Expression::NumericLiteral(literal) => (
                Literal::Float(literal.value),
                self.ctx.krate.types.intern(Type::Float),
            ),
            _ => return Ok(None),
        };
        Ok(Some(pair))
    }

    /// Lower a `static foo(..)` class method to a receiver-free HIR function.
    ///
    /// This is the static counterpart to [`Self::class_function`]: the resulting
    /// function has no `this` parameter and is owned by
    /// [`FunctionOwner::ClassStaticMethod`], so codegen emits an associated
    /// function `Class::foo(..)` resolvable via qualified access `Class.foo(..)`.
    pub(in crate::lowering) fn class_static_function(
        &mut self,
        class_text: &str,
        class_name: smelt_hir::Symbol,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let class_ty = self.ctx.krate.types.intern(Type::Class {
            name: class_name,
            args: Vec::new(),
        });
        self.class_function_impl(class_text, class_name, class_ty, method, false, true, &[])
    }

    /// Lower an instance method or constructor of a class to a HIR function.
    ///
    /// Non-constructor methods take an implicit leading `this` receiver;
    /// constructors run field and parameter-property initializers. Static
    /// methods use [`Self::class_static_function`] instead.
    pub(in crate::lowering) fn class_function(
        &mut self,
        class_text: &str,
        class_name: smelt_hir::Symbol,
        class_ty: smelt_hir::TypeId,
        method: &oxc::ast::ast::MethodDefinition<'_>,
        is_constructor: bool,
        field_initializers: &[(
            smelt_hir::Symbol,
            ClassFieldInit<'_>,
            smelt_hir::TypeId,
            Span,
        )],
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        self.class_function_impl(
            class_text,
            class_name,
            class_ty,
            method,
            is_constructor,
            false,
            field_initializers,
        )
    }

    /// Shared implementation for instance, constructor, and static class
    /// functions. `is_static` suppresses the implicit `this` receiver and routes
    /// ownership to [`FunctionOwner::ClassStaticMethod`].
    #[expect(
        clippy::too_many_arguments,
        reason = "class function lowering threads the receiver/constructor flags through one shared body"
    )]
    fn class_function_impl(
        &mut self,
        class_text: &str,
        class_name: smelt_hir::Symbol,
        class_ty: smelt_hir::TypeId,
        method: &oxc::ast::ast::MethodDefinition<'_>,
        is_constructor: bool,
        is_static: bool,
        field_initializers: &[(
            smelt_hir::Symbol,
            ClassFieldInit<'_>,
            smelt_hir::TypeId,
            Span,
        )],
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        // An ABSTRACT generic method is lowered as a method too, with a body
        // that throws (`ModuleBuilder::abstract_generic_method`): its
        // implementations override it, which the polymorphic class handle
        // dispatches to with the method's own type parameters kept.
        let abstract_body = method.value.body.is_none()
            && method.r#type == MethodDefinitionType::TSAbstractMethodDefinition;
        let function_body = method.value.body.as_deref();
        if function_body.is_none() && !abstract_body {
            return Err(SmeltError::unsupported(
                self.span(method.span.start, method.span.end),
                "declare methods are not lowered yet",
            ));
        }
        let statements: &[oxc::ast::ast::Statement<'_>] =
            function_body.map_or(&[], |function_body| function_body.statements.as_slice());
        let body_span = function_body.map_or(method.span, |function_body| function_body.span);
        let method_name = if is_constructor {
            self.ctx.krate.symbols.intern("new")
        } else {
            let source_name = self.property_key_symbol(&method.key)?;
            accessor_prefix(method.kind).map_or(source_name, |prefix| {
                self.accessor_method_name(prefix, source_name)
            })
        };
        let (method_type_params, return_ty, lowered) = self.with_method_type_parameter_scope(
            method.value.type_parameters.as_deref(),
            |this, method_type_params| {
                let return_ty = if is_constructor {
                    if method.value.return_type.is_some() {
                        return Err(SmeltError::unsupported(
                            this.span(method.span.start, method.span.end),
                            "constructors cannot declare return types",
                        ));
                    }
                    class_ty
                } else if method.kind == MethodDefinitionKind::Set {
                    this.ctx.krate.types.intern(Type::UNDEFINED)
                } else {
                    method
                        .value
                        .return_type
                        .as_ref()
                        .map(|annotation| {
                            this.method_return_annotation_type(method, &annotation.type_annotation)
                        })
                        .transpose()?
                        .or_else(|| this.checker_method_return_type(method))
                        .unwrap_or_else(|| {
                            let unknown = this.erase(ErasureReason::MissingAnnotation);
                            if method.value.r#async && !method.value.generator {
                                this.ctx.krate.types.intern(Type::Future(unknown))
                            } else {
                                unknown
                            }
                        })
                };
                if method.value.r#async
                    && !method.value.generator
                    && !matches!(this.ctx.krate.types.get(return_ty), Some(Type::Future(_)))
                {
                    return Err(SmeltError::unsupported(
                        this.span(method.span.start, method.span.end),
                        "async methods must declare a Promise<T> return type",
                    ));
                }

                let saved_class = this.current_class.replace(class_text.to_owned());
                // `this` in a static method of a class with module-global
                // statics is the class itself, exactly as in a static field
                // initializer: `this.n` is the class's static `n`, read and
                // written through its storage, and `new this()` constructs
                // the class. (A per-evaluation class's static methods are its
                // frame's methods instead, where `this` is the frame.)
                let saved_static_this =
                    is_static.then(|| this.static_initializer_class.replace(class_text.to_owned()));
                // A static method's `this` is the class it is called on
                // (`ModuleBuilder::static_method_this`); a generic class's
                // statics name no class parameter, so only a non-generic class
                // takes a receiver.
                let receiver_class = matches!(
                    this.ctx.krate.types.get(class_ty),
                    Some(Type::Class { args, .. }) if args.is_empty()
                )
                .then(|| (class_text.to_owned(), class_name));
                let saved_method_this = is_static
                    .then(|| std::mem::replace(&mut this.static_method_this, receiver_class));
                let ctx =
                    this.nested_fn_ctx(BodyKind::Method, method.value.r#async, Some(return_ty));
                let scope = ScopeGroups::MEMBER_BODY;
                let lowered = this.with_nested_body(ctx, scope, |this, _| {
                    let mut body = Body::new(None, this.span(body_span.start, body_span.end));
                    body.set_generator(method.value.generator);
                    let mut params = Vec::new();
                    let this_symbol = this.ctx.krate.symbols.intern("this");
                    let this_local = body.push_local(LocalDecl {
                        name: Some(this_symbol),
                        ty: class_ty,
                        mutable: true,
                        span: this.span(method.span.start, method.span.start),
                    });
                    // A static method has no `this` receiver: it must not bind `this` and
                    // must not carry a receiver parameter, so it lowers to a receiver-free
                    // associated function.
                    if is_constructor {
                        this.fn_ctx.constructor_this = Some(this_local);
                    }
                    if !is_static {
                        this.scope.bind("this".to_owned(), this_local);
                        if !is_constructor {
                            body.params.push(this_local);
                            params.push(Param {
                                name: this_symbol,
                                local: this_local,
                                ty: class_ty,
                                span: this.span(method.span.start, method.span.start),
                            });
                        }
                    }
                    // A per-evaluation class binds its name to its frame, and
                    // its constructor takes the frame first
                    // (`decls::evaluation_statics`).
                    if !is_static {
                        let named = if this.lowering_evaluation_statics.is_some() {
                            this.function_identifiers(&method.value)
                        } else {
                            std::collections::HashSet::new()
                        };
                        let span = this.span(method.span.start, method.span.start);
                        if let Some(param) = this.bind_evaluation_frame(
                            class_name,
                            class_ty,
                            this_local,
                            is_constructor,
                            &named,
                            span,
                            &mut body,
                        ) {
                            params.push(param);
                        }
                    }

                    let mut bound_params = Vec::new();
                    let mut parameter_property_initializers = Vec::new();
                    // A method that reads `arguments` takes the list of them
                    // (`lowering::arguments_forwarding`).
                    let mut arguments_forwarding = this.arguments_forwarding_params(
                        &method.value,
                        &mut body,
                        &mut |builder, _, param| builder.function_parameter_abi(param),
                    )?;
                    let arguments_rest = arguments_forwarding
                        .as_ref()
                        .map(|forwarding| forwarding.rest_at(params.len()));
                    if let Some(forwarding) = &mut arguments_forwarding {
                        params.push(forwarding.param.clone());
                        for (name, local) in std::mem::take(&mut forwarding.bound) {
                            this.scope.bind(name, local);
                        }
                        bound_params.append(&mut forwarding.preludes);
                    }
                    for (index, param) in method.value.params.items.iter().enumerate() {
                        if is_constructor && (param.accessibility.is_some() || param.readonly) {
                            let (param_name, span) = match &param.pattern {
                                BindingPattern::BindingIdentifier(binding) => (
                                    this.intern_source_name(binding.name.as_str()),
                                    this.span(binding.span.start, binding.span.end),
                                ),
                                _ => (
                                    this.intern_source_name(&format!("__param{index}")),
                                    this.span(param.span.start, param.span.end),
                                ),
                            };
                            // The declared (non-`Optional`) type is the field's type: the
                            // widened ABI slot only exists to carry "argument omitted". The
                            // initializing local is resolved after the default prelude runs,
                            // so a defaulted parameter property stores the applied value.
                            let field_ty = this.parameter_property_type(param)?;
                            let field = Field {
                                name: param_name,
                                ty: field_ty,
                                visibility: visibility(param.accessibility),
                                optional: false,
                                span,
                            };
                            this.classes.extend_fields(class_text.to_owned(), [field]);
                            parameter_property_initializers.push((
                                param_name,
                                binding_source_name(&param.pattern).map(str::to_owned),
                                field_ty,
                                span,
                            ));
                        }
                        if arguments_rest.is_some() {
                            continue;
                        }
                        let declared_ty = this.function_parameter_type(param)?;
                        let (param_name, span, source_name) =
                            if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                                (
                                    this.intern_source_name(binding.name.as_str()),
                                    this.span(binding.span.start, binding.span.end),
                                    Some(binding.name.to_string()),
                                )
                            } else {
                                let synthetic_name = format!("__param{index}");
                                (
                                    this.intern_source_name(&synthetic_name),
                                    this.span(param.span.start, param.span.end),
                                    None,
                                )
                            };
                        // Methods and constructors take parameter defaults through exactly the
                        // machinery plain functions use (see `function_declaration_named`): the
                        // ABI parameter widens to `Optional<T>` and a body prelude applies the
                        // declared initializer, so an omitted argument evaluates the source
                        // default instead of the Rust type's zero value. Defaults that already
                        // equal the type's zero value keep the plain ABI, matching the free
                        // function rule.
                        let (abi_ty, default_initializer) =
                            this.defaulted_parameter_abi(param, declared_ty);
                        let local = body.push_local(LocalDecl {
                            name: Some(param_name),
                            ty: abi_ty,
                            mutable: false,
                            span,
                        });
                        body.params.push(local);
                        if let Some(source_name) = source_name {
                            this.scope.bind(source_name, local);
                        }
                        bound_params.extend(BoundParam::new(
                            param,
                            default_initializer,
                            (local, abi_ty),
                            (param_name, span),
                        ));
                        params.push(Param {
                            name: param_name,
                            local,
                            ty: abi_ty,
                            span,
                        });
                    }
                    // A rest parameter binds the list of the remaining arguments, exactly as
                    // in `function_declaration_named`.
                    let rest = match method.value.params.rest.as_ref() {
                        _ if arguments_rest.is_some() => arguments_rest,
                        Some(rest) => {
                            let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument
                            else {
                                return Err(SmeltError::unsupported(
                                    this.span(rest.span.start, rest.span.end),
                                    "destructured rest parameters need rest binding lowering",
                                ));
                            };
                            let declared = match rest
                                .type_annotation
                                .as_ref()
                                .map(|annotation| this.ts_type_to_hir(&annotation.type_annotation))
                                .transpose()
                            {
                                Ok(Some(declared)) => declared,
                                Ok(None) => {
                                    let item = this.erase(ErasureReason::MissingAnnotation);
                                    this.ctx.krate.types.intern(Type::List(item))
                                }
                                Err(error) => {
                                    return Err(error);
                                }
                            };
                            // A fixed-width tuple rest is fixed parameters plus a tuple
                            // binding of them (`lowering::tuple_rest`).
                            if let Some(elements) = this.fixed_tuple_rest_elements(declared) {
                                let span = this.span(binding.span.start, binding.span.end);
                                for param in this.bind_tuple_rest_params(
                                    binding.name.as_str(),
                                    declared,
                                    &elements,
                                    crate::lowering::tuple_rest::tuple_rest_required(
                                        rest.type_annotation.as_deref(),
                                    ),
                                    span,
                                    &mut body,
                                ) {
                                    params.push(Param {
                                        name: param.name,
                                        local: param.local,
                                        ty: param.ty,
                                        span,
                                    });
                                }
                                None
                            } else {
                                let (ty, item_ty) = match this.rest_param_array_type(declared) {
                                    Ok(pair) => pair,
                                    Err(error) => {
                                        return Err(error);
                                    }
                                };
                                let param_name = this.intern_source_name(binding.name.as_str());
                                let span = this.span(binding.span.start, binding.span.end);
                                let local = body.push_local(LocalDecl {
                                    name: Some(param_name),
                                    ty,
                                    mutable: false,
                                    span,
                                });
                                body.params.push(local);
                                this.scope.bind(binding.name.to_string(), local);
                                let index = params.len();
                                params.push(Param {
                                    name: param_name,
                                    local,
                                    ty,
                                    span,
                                });
                                Some(RestParam { index, item_ty })
                            }
                        }
                        None => None,
                    };
                    // A class that is only declared needs its signatures.
                    if this.declaring_class() {
                        return Ok((body, params, rest, Vec::new()));
                    }
                    // A DERIVED constructor initializes its own fields and parameter
                    // properties when `super(...)` returns, not on entry: JavaScript runs the
                    // base constructor over the instance first, so a field the derived class
                    // redeclares (`msg = 'hi'` over the base's `msg = 'x'`) must be written
                    // after the base's initialization, never before it.
                    let defer_own_initializers = is_constructor
                        && this.classes.base(class_text).is_some()
                        && statements
                            .iter()
                            .any(|statement| Self::is_super_call_statement(statement));
                    if is_constructor && !defer_own_initializers {
                        this.emit_class_field_initializers(
                            this_local,
                            class_ty,
                            field_initializers,
                            &mut body,
                        )?;
                    }

                    if arguments_rest.is_none() {
                        this.bind_arguments_to_rest(&method.value.params);
                    }
                    let mut errors = Vec::new();
                    if let Err(error) = this.bind_parameters(bound_params, &mut body) {
                        errors.push(error);
                    }
                    // Parameter properties are emitted after the default prelude so a
                    // `constructor(public size = 10)` stores `10`, not the `Optional` slot.
                    let resolved_parameter_properties = parameter_property_initializers
                        .into_iter()
                        .filter_map(|(field, source_name, ty, span)| {
                            let local = source_name
                                .and_then(|source_name| this.scope.lookup(&source_name))?;
                            Some((field, local, ty, span))
                        })
                        .collect::<Vec<_>>();
                    if is_constructor && !defer_own_initializers {
                        this.emit_parameter_property_initializers(
                            this_local,
                            class_ty,
                            &resolved_parameter_properties,
                            &mut body,
                        );
                    }
                    if let Err(error) = this.predeclare_body(statements, &mut body) {
                        errors.push(error);
                    }
                    let generator_yields = method.value.generator.then(|| {
                        this.initialize_generator_yield_accumulator(&method.value, &mut body)
                    });
                    this.fn_ctx.generator = generator_yields;
                    for statement in crate::lowering::hoisting::hoisted_statements(statements) {
                        // `super(...)` has no callee to defer to once inheritance is flattened
                        // into the derived struct, so it lowers to the base's initialization
                        // applied to `this` instead of running as an ordinary call.
                        if Self::is_super_call_statement(statement) {
                            if let Err(error) = this.lower_super_call_statement(
                                statement, this_local, class_ty, class_text, &mut body,
                            ) {
                                errors.push(error);
                            }
                            if defer_own_initializers {
                                // The fields of the parameter properties come first.
                                for (field, _, _, span) in &resolved_parameter_properties {
                                    this.guard_field_definition(
                                        (this_local, class_ty),
                                        *field,
                                        *span,
                                        &mut body,
                                    );
                                }
                                if let Err(error) = this.emit_class_field_initializers(
                                    this_local,
                                    class_ty,
                                    field_initializers,
                                    &mut body,
                                ) {
                                    errors.push(error);
                                }
                                this.emit_parameter_property_initializers(
                                    this_local,
                                    class_ty,
                                    &resolved_parameter_properties,
                                    &mut body,
                                );
                            }
                            continue;
                        }
                        if let Err(error) = this.statement(statement, &mut body) {
                            errors.push(error);
                        }
                    }
                    if abstract_body {
                        // Reached only when no subclass implementation
                        // overrides the call, which TypeScript rules out.
                        let string_ty = this.ctx.krate.types.intern(Type::String);
                        let message = body.push_expr(Expr {
                            kind: ExprKind::Literal(Literal::String(
                                "TypeError: an abstract method was called".to_owned(),
                            )),
                            ty: string_ty,
                            span: this.span(method.span.start, method.span.end),
                        });
                        body.push_stmt(smelt_hir::Stmt::Throw(message));
                    }
                    if let Some(accumulator) = generator_yields {
                        Self::push_generator_return(accumulator, &method.value, &mut body);
                    }
                    if method.value.r#async {
                        body.finish_async();
                    }
                    Ok((body, params, rest, errors))
                });
                this.current_class = saved_class;
                if let Some(saved) = saved_static_this {
                    this.static_initializer_class = saved;
                }
                if let Some(saved) = saved_method_this {
                    this.static_method_this = saved;
                }
                Ok((method_type_params, return_ty, lowered))
            },
        )?;
        let (body, params, rest, errors) = lowered?;
        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }
        let body_id = (!self.declaring_class()).then(|| self.ctx.krate.push_body(body));
        let item = self.declare_class_member(Item::Function(Function {
            name: method_name,
            span: self.span(method.span.start, method.span.end),
            // A method's own type parameters (`map<U>(..)`) are its own
            // generics, as a free function's are: codegen emits them as Rust
            // generics on the method (`fn map<U: ..>(&self, ..)`) when they
            // lift, and erases only the ones that do not. A constructor takes
            // its generics from the class.
            type_params: if is_constructor {
                Vec::new()
            } else {
                method_type_params
            },
            params,
            rest: rest.map(|rest| rest.index),
            required_params: Some(Self::formal_parameters_required_count(&method.value.params)),
            // `Function.length` of the method (or, for a constructor, of the
            // class), so a method read as a value (`k.m`) reports its own
            // arity rather than its parameter count.
            length: Some(Self::formal_parameters_function_length(
                &method.value.params,
            )),
            return_ty,
            is_async: method.value.r#async,
            is_test: false,
            body: body_id,
            owner: if is_constructor {
                FunctionOwner::Constructor { class: class_name }
            } else if is_static {
                FunctionOwner::ClassStaticMethod {
                    class: class_name,
                    method: method_name,
                }
            } else {
                FunctionOwner::ClassMethod {
                    class: class_name,
                    method: method_name,
                }
            },
        }));
        Ok(item)
    }
}

/// Return the source identifier a parameter pattern binds, if it binds one.
///
/// Parameter properties (`constructor(public value: T)`) always bind a plain
/// identifier, so this is how their initializing local is looked back up in the
/// local scope after the parameter-default prelude may have shadowed it.
fn binding_source_name<'src>(pattern: &'src BindingPattern<'src>) -> Option<&'src str> {
    match pattern {
        BindingPattern::BindingIdentifier(binding) => Some(binding.name.as_str()),
        _ => None,
    }
}

/// The prefix of the method a getter or a setter lowers to (`None` for any
/// other method).
const fn accessor_prefix(kind: MethodDefinitionKind) -> Option<&'static str> {
    match kind {
        MethodDefinitionKind::Get => Some("__smelt_get_"),
        MethodDefinitionKind::Set => Some("__smelt_set_"),
        MethodDefinitionKind::Constructor | MethodDefinitionKind::Method => None,
    }
}
