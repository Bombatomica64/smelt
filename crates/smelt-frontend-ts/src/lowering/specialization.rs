//! TypeScript specialization-manifest lookup and class-member materialization.

use crate::lowering::body_arena::BodyArena;
use crate::lowering::support::source_spelling;
use smelt_hir::ErasureReason;
use std::path::Path;

use super::{
    Allocator, Body, Expr, ExprKind, Expression, Field, FunctionOwner, FunctionType, Item, Literal,
    LocalDecl, MethodDefinitionKind, ModuleBuilder, ParseOptions, Parser, SmeltError, SourceType,
    Span, SpecializationData, Statement, Type, Visibility,
};

/// Returns specialization data for one exact TypeScript source path.
pub(super) fn specialization_for_path(
    path: &str,
    manifest: Option<&smelt_specialize::SpecializationManifest>,
) -> Option<SpecializationData> {
    let manifest = manifest?;
    if manifest.language != smelt_specialize::HostLanguage::TypeScript {
        return None;
    }
    let module = manifest
        .modules
        .iter()
        .find(|module| paths_match(path, &module.path))
        .or_else(|| {
            (path == "<memory>" && manifest.modules.len() == 1)
                .then(|| manifest.modules.first())
                .flatten()
        })
        .cloned()?;
    Some(SpecializationData {
        module,
        values: manifest.values.nodes.clone(),
        required_adapters: manifest.required_adapters.clone(),
    })
}

/// Compares source paths after canonicalization when both files exist.
fn paths_match(frontend: &str, materialized: &str) -> bool {
    if frontend == materialized {
        return true;
    }
    match (
        Path::new(frontend).canonicalize(),
        Path::new(materialized).canonicalize(),
    ) {
        (Ok(frontend), Ok(materialized)) => frontend == materialized,
        _ => false,
    }
}

/// The text a lifted callable is re-parsed from, and whether its spans are
/// the file's own.
struct LiftSource {
    /// `const __smelt_lifted = <callable>;`, left-padded when aligned.
    text: String,
    /// The callable starts at its offset in the file, so every span the parser
    /// reports for it addresses the same bytes of the file.
    aligned: bool,
}

/// Wrap `callable` (which starts at byte `offset` of the file) as a const
/// initializer, padded with spaces so it lands at `offset` again.
///
/// Re-parsed text has its own span space, and a span the lowering looks
/// checker facts up by, or reports a diagnostic at, must be the file's
///. Padding keeps the spaces identical; a callable too
/// close to the start of the file for the prefix to fit is not aligned.
fn file_aligned_lift_source(offset: usize, callable: &str) -> LiftSource {
    const PREFIX: &str = "const __smelt_lifted = ";
    offset.checked_sub(PREFIX.len()).map_or_else(
        || LiftSource {
            text: format!("{PREFIX}{callable};"),
            aligned: false,
        },
        |padding| LiftSource {
            text: format!("{}{PREFIX}{callable};", " ".repeat(padding)),
            aligned: true,
        },
    )
}

/// Whether `source` parses as exactly one `function` expression.
///
/// A source-mapped callable span can run on to the end of the statement that
/// holds the expression (`function () { ... };`), so the span is parsed as the
/// initializer of one declaration, where a trailing `;` ends the statement, and
/// anything past that one statement rejects it.
fn source_is_function_expression(source: &str) -> bool {
    let wrapped = format!("const __smelt_probe = {source}");
    let allocator = Allocator::default();
    let parsed = Parser::new(
        &allocator,
        &wrapped,
        SourceType::default().with_typescript(true),
    )
    .with_options(ParseOptions::default())
    .parse();
    parsed.diagnostics.is_empty()
        && parsed.program.body.len() == 1
        && matches!(
            parsed.program.body.first(),
            Some(Statement::VariableDeclaration(variable))
                if variable.declarations.first().and_then(|declaration| declaration.init.as_ref()).is_some_and(|init| {
                    matches!(init.without_parentheses(), Expression::FunctionExpression(_))
                })
        )
}

impl ModuleBuilder<'_> {
    /// Returns whether provenance points at a nested function expression.
    pub(super) fn materialized_callable_needs_lift(
        &self,
        provenance: &smelt_specialize::CallableProvenance,
    ) -> bool {
        let start = usize::try_from(provenance.span.start).unwrap_or(usize::MAX);
        let end = usize::try_from(provenance.span.end).unwrap_or(usize::MAX);
        self.source
            .get(start..end)
            .is_some_and(source_is_function_expression)
    }

    /// Lifts a source-mapped decorator callable into a hidden class method.
    pub(super) fn lift_materialized_class_callable(
        &mut self,
        provenance: &smelt_specialize::CallableProvenance,
        signature: &smelt_specialize::FunctionSignature,
        hidden_name: &str,
        class_name: smelt_hir::Symbol,
        class_ty: smelt_hir::TypeId,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        // The span is read out of THIS file's text, so it must name this file
        //. The TypeScript guest's `code_hash` covers the
        // emitted JavaScript, not these bytes, so the file is what can be
        // checked here (`CallableProvenance::span_matches`).
        if !paths_match(&self.path, &provenance.span.file) {
            return Err(SmeltError::native_specialization_adapter_required(
                self.materialized_span(&provenance.span),
                "typescript.callable-source",
                &format!(
                    "callable '{}' is declared in '{}', not in the module being lowered",
                    provenance.qualified_name, provenance.span.file
                ),
            ));
        }
        let start = usize::try_from(provenance.span.start).unwrap_or(usize::MAX);
        let end = usize::try_from(provenance.span.end).unwrap_or(usize::MAX);
        let source = self.source.get(start..end).ok_or_else(|| {
            SmeltError::native_specialization_adapter_required(
                self.materialized_span(&provenance.span),
                "typescript.callable-source",
                &format!(
                    "callable '{}' has an invalid source span",
                    provenance.qualified_name
                ),
            )
        })?;
        let function_start = source.find("function").ok_or_else(|| {
            SmeltError::native_specialization_adapter_required(
                self.materialized_span(&provenance.span),
                "typescript.callable-source",
                &format!(
                    "callable '{}' does not map to a source function expression",
                    provenance.qualified_name
                ),
            )
        })?;
        let function_end = source.rfind('}').ok_or_else(|| {
            SmeltError::native_specialization_adapter_required(
                self.materialized_span(&provenance.span),
                "typescript.callable-source",
                &format!(
                    "callable '{}' has no complete source body",
                    provenance.qualified_name
                ),
            )
        })?;
        let callable_source = &source[function_start..=function_end];
        let wrapped =
            file_aligned_lift_source(start.saturating_add(function_start), callable_source);
        let allocator = Allocator::default();
        let mut parsed = Parser::new(
            &allocator,
            &wrapped.text,
            SourceType::default().with_typescript(true),
        )
        .with_options(ParseOptions::default())
        .parse();
        if !parsed.diagnostics.is_empty() {
            return Err(SmeltError::native_specialization_adapter_required(
                self.materialized_span(&provenance.span),
                "typescript.callable-source",
                &format!(
                    "callable '{}' could not be parsed from its source span",
                    provenance.qualified_name
                ),
            ));
        }
        crate::asserted_targets::unwrap(&mut parsed.program, &allocator);
        crate::reflect_calls::rewrite(&mut parsed.program, &allocator);
        crate::generator_params::bind_at_call(&mut parsed.program, &allocator);
        let function = parsed
            .program
            .body
            .first()
            .and_then(|statement| match statement {
                Statement::VariableDeclaration(variable) => variable.declarations.first(),
                _ => None,
            })
            .and_then(|declaration| declaration.init.as_ref())
            .and_then(|expression| match expression {
                Expression::FunctionExpression(function) => Some(function.as_ref()),
                _ => None,
            })
            .ok_or_else(|| {
                SmeltError::native_specialization_adapter_required(
                    self.materialized_span(&provenance.span),
                    "typescript.callable-source",
                    &format!(
                        "callable '{}' is not a liftable function expression",
                        provenance.qualified_name
                    ),
                )
            })?;
        let hint = self.materialized_static_type(&smelt_specialize::StaticType::Function(
            Box::new(signature.clone()),
        ));
        let capture_items = provenance
            .captures
            .iter()
            .map(|(name, value)| {
                let capture = self.materialized_value(*value).ok_or_else(|| {
                    SmeltError::native_specialization_adapter_required(
                        self.materialized_span(&provenance.span),
                        "typescript.callable-captures",
                        &format!("capture '{name}' is absent from the value graph"),
                    )
                })?;
                let smelt_specialize::GraphValueKind::FunctionRef(capture) = &capture.value else {
                    return Err(SmeltError::native_specialization_adapter_required(
                        self.materialized_span(&provenance.span),
                        "typescript.callable-captures",
                        &format!("capture '{name}' is not a source callable"),
                    ));
                };
                let expected = capture
                    .qualified_name
                    .rsplit('.')
                    .next()
                    .unwrap_or(&capture.qualified_name);
                // A capture is a callable of the file its own span names: a
                // same-named function of another file is not it, however close
                // its offset.
                let capture_file = self.ctx.krate.modules.iter().find_map(|module| {
                    paths_match(&module.source.path, &capture.span.file)
                        .then_some(module.source.file)
                });
                let item = self
                    .ctx
                    .krate
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(index, item)| {
                        let Item::Function(candidate_function) = item else {
                            return None;
                        };
                        let candidate_file = if paths_match(&self.path, &capture.span.file) {
                            Some(self.file_id)
                        } else {
                            capture_file
                        };
                        if candidate_file != Some(candidate_function.span.file) {
                            return None;
                        }
                        let function_name = self.ctx.krate.symbols.get(candidate_function.name)?;
                        let owner_name = match candidate_function.owner {
                            FunctionOwner::ClassMethod { method, .. } => {
                                self.ctx.krate.symbols.get(method)
                            }
                            _ => None,
                        };
                        (function_name == expected || owner_name == Some(expected)).then_some((
                            candidate_function.span.start.abs_diff(capture.span.start),
                            index,
                        ))
                    })
                    .min_by_key(|(distance, _)| *distance)
                    .and_then(|(_, index)| u32::try_from(index).ok())
                    .map(smelt_hir::ItemId)
                    .ok_or_else(|| {
                        SmeltError::native_specialization_adapter_required(
                            self.materialized_span(&provenance.span),
                            "typescript.callable-captures",
                            &format!("capture '{name}' has no lowered source callable"),
                        )
                    })?;
                Ok((name.clone(), self.function_of_method(item)?))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let previous = capture_items
            .iter()
            .map(|(name, item)| (name.clone(), self.items.insert(name.clone(), *item)))
            .collect::<Vec<_>>();
        // Spans of the re-parsed text are this file's spans when the text was
        // aligned to its offset; otherwise they address unrelated nodes, so the
        // checker facts keyed by span are switched off for the lift, as
        // `lower_respelled_annotation` does.
        let saved_facts = if wrapped.aligned {
            None
        } else {
            self.ts_facts.take()
        };
        let lifted = self.function_expression_item_with_receiver(
            hidden_name,
            function,
            Some(hint),
            Some((class_name, class_ty)),
        );
        if saved_facts.is_some() {
            self.ts_facts = saved_facts;
        }
        for (name, item) in previous {
            if let Some(item) = item {
                self.items.insert(name, item);
            } else {
                self.items.remove(&name);
            }
        }
        lifted.map_err(|error| {
            SmeltError::native_specialization_adapter_required(
                self.materialized_span(&provenance.span),
                "typescript.callable-lift",
                &format!(
                    "callable '{}' could not be lifted: {}",
                    provenance.qualified_name, error.message
                ),
            )
        })
    }

    /// The function JavaScript has for the method `item`: it takes its instance
    /// from its call (`value.call(this, name)`), not as a first parameter. Any
    /// other function is its own.
    fn function_of_method(
        &mut self,
        item: smelt_hir::ItemId,
    ) -> Result<smelt_hir::ItemId, SmeltError> {
        let Item::Function(method) = self.item_ref(item) else {
            return Ok(item);
        };
        let FunctionOwner::ClassMethod { class, .. } = method.owner else {
            return Ok(item);
        };
        let mut function = method.clone();
        let span = function.span;
        let receiver = function.params.remove(0);
        let mut body = Body::new(None, span);
        let untyped = self.erase_with(ErasureReason::RuntimeNarrowing, "this");
        let this = body.push_expr(Expr {
            kind: ExprKind::ThisRead,
            ty: untyped,
            span,
        });
        let converted = body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: this,
                target: receiver.ty,
            },
            ty: receiver.ty,
            span,
        });
        let mut args = vec![self.called_on_instance(receiver.ty, converted, span, &mut body)];
        for param in &mut function.params {
            param.local = body.push_local(LocalDecl {
                name: Some(param.name),
                ty: param.ty,
                mutable: false,
                span: param.span,
            });
            body.params.push(param.local);
            args.push(body.push_expr(Expr {
                kind: ExprKind::Local(param.local),
                ty: param.ty,
                span: param.span,
            }));
        }
        let callee = body.push_expr(Expr {
            kind: ExprKind::Item(item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
            ty: self.item_expr_type(item, span)?,
            span,
        });
        let call = body.push_expr(Expr {
            kind: ExprKind::Call { callee, args },
            ty: function.return_ty,
            span,
        });
        body.push_stmt(smelt_hir::Stmt::Return(Some(call)));
        let of_class = self.ctx.class_type_params.get(&class).cloned();
        function
            .type_params
            .splice(0..0, of_class.unwrap_or_default());
        function.name =
            self.intern_synthesized_name(&format!("__smelt_function_of_method_{}", item.0));
        function.rest = function.rest.map(|rest| rest.saturating_sub(1));
        function.required_params = function
            .required_params
            .map(|required| required.saturating_sub(1));
        function.is_async = false;
        function.body = Some(self.ctx.krate.push_body(body));
        function.owner = FunctionOwner::Module;
        let function = self.ctx.krate.push_item(Item::Function(function));
        self.lifted_functions.insert(function);
        Ok(function)
    }

    /// Inserts ordered instance initializer calls into a constructor body.
    ///
    /// A field or accessor initializer goes right after the assignment to its own
    /// field, or at the end of the original body when there is no such
    /// assignment; every other initializer goes at constructor entry (position
    /// 0). Calls at the same position keep their given order.
    pub(super) fn prepend_materialized_initializer_calls(
        &mut self,
        constructor: smelt_hir::ItemId,
        initializers: &[(smelt_hir::ItemId, Option<String>, Option<String>)],
        class_ty: smelt_hir::TypeId,
        span: Span,
    ) -> Result<(), SmeltError> {
        let body_id = match self.item_ref(constructor) {
            Item::Function(function) => function.body,
            _ => None,
        }
        .ok_or_else(|| SmeltError::unsupported(span, "class constructor body is missing"))?;
        let methods = initializers
            .iter()
            .map(|(item, kind, name)| match self.item_ref(*item) {
                Item::Function(function) => Ok((function.name, kind.clone(), name.clone())),
                _ => Err(SmeltError::unsupported(
                    span,
                    "materialized initializer is not a function",
                )),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let this_symbol = self.ctx.krate.symbols.intern("this");
        let body_index = usize::try_from(body_id.0).unwrap_or(usize::MAX);
        let body =
            self.ctx.krate.bodies.get_mut(body_index).ok_or_else(|| {
                SmeltError::unsupported(span, "class constructor body is missing")
            })?;
        let this_local = body
            .locals
            .iter()
            .enumerate()
            .find_map(|(index, local)| {
                local
                    .name
                    .and_then(|name| (name == this_symbol).then_some(index))
            })
            .and_then(|index| u32::try_from(index).ok())
            .map(smelt_hir::LocalId)
            .ok_or_else(|| {
                SmeltError::unsupported(span, "class constructor receiver is missing")
            })?;
        let none = self.ctx.krate.types.intern(Type::UNDEFINED);
        let mut inserted = Vec::new();
        for (order, (method, kind, target_name)) in methods.into_iter().enumerate() {
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(this_local),
                ty: class_ty,
                span,
            });
            let call = body.push_expr(Expr {
                kind: ExprKind::Method {
                    receiver,
                    method,
                    args: Vec::new(),
                    type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                },
                ty: none,
                span,
            });
            inserted.push((
                order,
                kind,
                target_name,
                body.push_stmt(smelt_hir::Stmt::Expr(call)),
            ));
        }
        let root_index = usize::try_from(body.root.0).unwrap_or(usize::MAX);
        let original_len = body
            .blocks
            .get(root_index)
            .map_or(0, |root| root.stmts.len().saturating_sub(inserted.len()));
        let original_stmts = body
            .blocks
            .get(root_index)
            .and_then(|root| root.stmts.get(..original_len))
            .map_or_else(Vec::new, <[smelt_hir::StmtId]>::to_vec);
        let mut placed = inserted
            .into_iter()
            .map(|(order, kind, target_name, statement)| {
                let position = if matches!(kind.as_deref(), Some("field" | "accessor")) {
                    target_name
                        .as_deref()
                        .map(materialized_member_name)
                        .and_then(|name| {
                            let symbol = self.ctx.krate.symbols.intern(name);
                            original_stmts.iter().position(|statement_id| {
                                let Some(smelt_hir::Stmt::Assign { target, .. }) =
                                    body.stmt_at(*statement_id)
                                else {
                                    return false;
                                };
                                matches!(
                                    body.expr_at(*target),
                                    Some(Expr {
                                        kind: ExprKind::Field { field, .. },
                                        ..
                                    }) if *field == symbol
                                )
                            })
                        })
                        .map_or(original_len, |position| position.saturating_add(1))
                } else {
                    0
                };
                (position, order, statement)
            })
            .collect::<Vec<_>>();
        placed.sort_by_key(|(position, order, _)| (*position, *order));
        if let Some(root) = body.blocks.get_mut(root_index) {
            root.stmts.truncate(original_len);
            for (offset, (position, _, statement)) in placed.into_iter().enumerate() {
                root.stmts
                    .insert(position.saturating_add(offset), statement);
            }
        }
        Ok(())
    }

    /// The static field `class_name.member_key` declares or inherits, with
    /// whether it is the class's OWN field (not an ancestor's), found by its
    /// SOURCE key: the folded Rust rendering (`PI` -> `pi`) is not unique, so
    /// `Class.PI` would read a static `pi` declared before it (audit finding
    /// A13). `None` when the name is no class or declares no such static.
    pub(in crate::lowering) fn class_static_field_named(
        &self,
        class_name: &str,
        member_key: &str,
    ) -> Option<(smelt_hir::StaticField, bool)> {
        let in_flight = self.classes.statics_in_flight(class_name);
        let (own_fields, mut base) = if let Some(fields) = in_flight {
            (fields, self.classes.base(class_name).map(|base| base.0))
        } else {
            let class_item = self.classes.item(class_name)?;
            let Item::Class(class) = self.item_ref(class_item) else {
                return None;
            };
            (class.static_fields.as_slice(), class.base)
        };
        let named = |field: &&smelt_hir::StaticField| {
            source_spelling(&self.ctx.krate, field.name) == Some(member_key)
        };
        if let Some(field) = own_fields.iter().find(named) {
            return Some((field.clone(), true));
        }
        // A subclass inherits its ancestors' statics, after its own.
        for _ in 0..64_u32 {
            let declared = base.and_then(|name| self.class_by_symbol(name))?;
            if let Some(field) = declared.static_fields.iter().find(named) {
                return Some((field.clone(), false));
            }
            base = declared.base;
        }
        None
    }

    /// Where a write of the static field `member` lands, when `member` is
    /// `Class.field` for a class (not shadowed by a local) whose own mutable
    /// static `field` is, or that inherits a mutable static `field`.
    ///
    /// Never the ancestor's storage: in JavaScript `Sub.x = v` on a static
    /// `Sub` inherits creates an own property of `Sub` and leaves `Base.x`
    /// alone, which the class's inherited-static setter models
    /// ([`smelt_hir::StaticField::inherited`]).
    pub(in crate::lowering) fn static_field_write_storage(
        &self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
    ) -> Option<StaticWriteTarget> {
        self.static_member_write_target(&member.object, member.property.name.as_str())
    }

    /// Where a write of the static member keyed `name` of `object` lands
    /// ([`Self::static_field_write_storage`]); `name` is the member's source
    /// key, `#n` for a private name, so `C.#n = v` writes the class's own
    /// private static exactly as `C.n = v` writes a public one.
    pub(in crate::lowering) fn static_member_write_target(
        &self,
        object: &Expression<'_>,
        name: &str,
    ) -> Option<StaticWriteTarget> {
        // `this.x = v` in a static method writes the RECEIVER's `x`, which is
        // its own from then on whichever class declared it.
        if let Some((class_text, class)) = self.static_method_receiver(object) {
            let Some((field, _own)) = self.class_static_field_named(&class_text, name) else {
                return self.static_accessor_target(object, &class_text, name);
            };
            return field.mutable.then_some(StaticWriteTarget::Receiver {
                class,
                field: field.name,
                ty: field.ty,
            });
        }
        // `super.x = v` in a static member writes the same own property: only
        // an accessor of the base class runs instead (below).
        if let Some((base, Some(class))) = self.static_super_class(object)
            && let Some((field, _own)) = self.class_static_field_named(&base, name)
        {
            return field.mutable.then_some(StaticWriteTarget::Receiver {
                class,
                field: field.name,
                ty: field.ty,
            });
        }
        let class_name = self.static_class_receiver(object)?;
        let Some((field, own)) = self.class_static_field_named(&class_name, name) else {
            return self.static_accessor_target(object, &class_name, name);
        };
        if !own || !field.mutable {
            return None;
        }
        if let Some(access) = field.inherited {
            return Some(StaticWriteTarget::Inherited {
                access,
                ty: field.ty,
            });
        }
        let item = field.storage?;
        Some(StaticWriteTarget::Global {
            item,
            ty: self.mutable_global_type(item)?,
        })
    }

    /// A write of the static accessor `name` of `object`, which names
    /// `class_name`: its setter, and its getter for a write that reads first.
    fn static_accessor_target(
        &self,
        object: &Expression<'_>,
        class_name: &str,
        name: &str,
    ) -> Option<StaticWriteTarget> {
        let (setter, ty) = self.static_accessor_of(object, class_name, name, "__smelt_set_")?;
        let getter = self
            .static_accessor_of(object, class_name, name, "__smelt_get_")
            .map(|(getter, _)| getter);
        Some(StaticWriteTarget::Accessor { getter, setter, ty })
    }

    /// [`Self::static_accessor`] as `object`, which names `class_name`, calls
    /// it: `this` in a static method calls the half its receiver has.
    fn static_accessor_of(
        &self,
        object: &Expression<'_>,
        class_name: &str,
        name: &str,
        prefix: &str,
    ) -> Option<(StaticAccessor, smelt_hir::TypeId)> {
        let (accessor, ty) = self.static_accessor(class_name, name, prefix)?;
        let Some((_, class)) = self.static_method_receiver(object) else {
            return Some((accessor, ty));
        };
        let method = match accessor {
            StaticAccessor::Item(item) => match self.item_ref(item) {
                Item::Function(function) => function.name,
                _ => return None,
            },
            StaticAccessor::Dispatch { method, .. } => method,
        };
        let receiver = None;
        Some((
            StaticAccessor::Dispatch {
                receiver,
                class,
                method,
            },
            ty,
        ))
    }

    /// The static accessor half `prefix` (`__smelt_get_` or `__smelt_set_`)
    /// of `name` on the class `class_name` or a class it extends, with the
    /// accessor's value type (the getter's return, the setter's parameter).
    ///
    /// Requirements. Behaviour: `Class.name` runs the class's `static get
    /// name()`, and `Class.name = v` (also `+=`, `++`) its `static set
    /// name(v)`, as JavaScript does; they were refused. Type preservation:
    /// the read has the getter's declared return type. A static accessor of
    /// a base class read through a subclass runs with the declaring class as
    /// `this`, where JavaScript passes the subclass; a getter that reads
    /// `this` sees the base's statics. A body of the class itself lowers
    /// before the class has an item and names the half by the signature the
    /// class published ([`StaticAccessor::Dispatch`]).
    pub(in crate::lowering) fn static_accessor(
        &self,
        class_name: &str,
        name: &str,
        prefix: &str,
    ) -> Option<(StaticAccessor, smelt_hir::TypeId)> {
        let Some(class_item) = self.classes.item(class_name) else {
            let symbols = &self.ctx.krate.symbols;
            let Some((class, sig)) =
                self.classes
                    .static_accessor_in_flight(class_name, prefix, |key| {
                        symbols.get(key) == Some(name) || symbols.source(key) == Some(name)
                    })
            else {
                // Only a class whose bodies are being lowered is known to
                // declare no such accessor itself.
                if !self.classes.is_in_flight(class_name) {
                    return None;
                }
                let (base, _) = self.classes.base(class_name)?;
                let base = source_spelling(&self.ctx.krate, *base)?;
                return self.static_accessor(base, name, prefix);
            };
            let ty = if prefix == "__smelt_set_" {
                sig.params.first()?.ty
            } else {
                sig.return_ty
            };
            let method = sig.name;
            let receiver = Some(class);
            return Some((
                StaticAccessor::Dispatch {
                    receiver,
                    class,
                    method,
                },
                ty,
            ));
        };
        let Item::Class(class) = self.item_ref(class_item) else {
            return None;
        };
        let item = self.resolve_class_static_method(
            &self.static_methods_through_chain(class),
            &format!("{prefix}{name}"),
        )?;
        let Item::Function(function) = self.item_ref(item) else {
            return None;
        };
        let ty = if prefix == "__smelt_set_" {
            function.params.first()?.ty
        } else {
            function.return_ty
        };
        Some((StaticAccessor::Item(item), ty))
    }

    /// The call of a static accessor half with `args`, of type `ty`.
    pub(in crate::lowering) fn static_accessor_call(
        &mut self,
        accessor: StaticAccessor,
        args: Vec<smelt_hir::ExprId>,
        ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let kind = match accessor {
            StaticAccessor::Item(item) => {
                let callee = body.push_expr(Expr {
                    kind: ExprKind::Item(item, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                    ty: self.item_expr_type(item, span)?,
                    span,
                });
                ExprKind::Call { callee, args }
            }
            StaticAccessor::Dispatch {
                receiver,
                class,
                method,
            } => ExprKind::StaticDispatch {
                receiver,
                class,
                member: smelt_hir::StaticMember::Call(method),
                args,
                type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
            },
        };
        Ok(body.push_expr(Expr { kind, ty, span }))
    }

    /// The read of `field`, a static of a class: its getter for an inherited
    /// static, its live storage for one with storage, its literal for a
    /// constant (`None` when it is neither).
    pub(in crate::lowering) fn static_field_read(
        &mut self,
        field: &smelt_hir::StaticField,
        span: Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if let Some(access) = field.inherited {
            let callee = body.push_expr(Expr {
                kind: ExprKind::Item(access.getter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                ty: self.item_expr_type(access.getter, span)?,
                span,
            });
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::Call {
                    callee,
                    args: Vec::new(),
                },
                ty: field.ty,
                span,
            })));
        }
        if let Some(item) = field.storage {
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::GlobalGet { item },
                ty: field.ty,
                span,
            })));
        }
        Ok(field.value.clone().map(|value| {
            body.push_expr(Expr {
                kind: ExprKind::Literal(value),
                ty: field.ty,
                span,
            })
        }))
    }

    /// The class `this` names in a static field initializer, when one is
    /// being lowered and no binding of `this` is in scope.
    pub(in crate::lowering) fn static_initializer_this(&self) -> Option<String> {
        let class = self.static_initializer_class.clone()?;
        (!self.scope.is_bound("this")).then_some(class)
    }

    /// The receiver class `object` names when it is `this` inside a static
    /// method whose `this` is the class it was called on
    /// (`ModuleBuilder::static_method_this`): the method's class (registry key
    /// and symbol), which bounds the receiver.
    pub(in crate::lowering) fn static_method_receiver(
        &self,
        object: &Expression<'_>,
    ) -> Option<(String, smelt_hir::Symbol)> {
        if !matches!(object, Expression::ThisExpression(_)) || self.scope.is_bound("this") {
            return None;
        }
        self.static_method_this.clone()
    }

    /// A [`ExprKind::StaticDispatch`] on the static method's own receiver
    /// (`receiver: None`) bounded by `class`.
    pub(in crate::lowering) fn static_dispatch_expr(
        class: smelt_hir::Symbol,
        member: smelt_hir::StaticMember,
        args: Vec<smelt_hir::ExprId>,
        ty: smelt_hir::TypeId,
        span: Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        body.push_expr(Expr {
            kind: ExprKind::StaticDispatch {
                receiver: None,
                class,
                member,
                args,
                type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
            },
            ty,
            span,
        })
    }

    /// The class a static-member receiver names: a class identifier no
    /// lexical binding shadows, a class read through a namespace import
    /// (`ns.C`), or `this` inside a static field initializer (see
    /// `ModuleBuilder::static_initializer_class`).
    ///
    /// A class whose body is being lowered (`static bump() { Box.n++ }`) is
    /// not registered yet, so only a LEXICAL binding of the spelling
    /// disqualifies an identifier (a parameter named like the class is that
    /// parameter, A4); the callers ask the class tables.
    pub(in crate::lowering) fn static_class_receiver(
        &self,
        object: &Expression<'_>,
    ) -> Option<String> {
        if let Some(class) = self.tested_private_class(object) {
            return Some(class);
        }
        match object {
            Expression::Identifier(class_name) => (!matches!(
                self.resolve_value(class_name.name.as_str()),
                super::resolve::ValueBinding::Local(_)
            ))
            .then(|| class_name.name.to_string()),
            Expression::ThisExpression(_) => self.static_initializer_this(),
            Expression::Super(_) => self.static_super_class(object).map(|(base, _)| base),
            _ => self.namespace_class_path(object),
        }
    }

    /// Lowers a static member read: a static with storage (every mutable
    /// one, and a `readonly` one whose initializer is not a literal) reads
    /// it (`GlobalGet`), a constant one is its literal.
    pub(super) fn materialized_static_member(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        self.static_member_read(
            &member.object,
            member.property.name.as_str(),
            member.span,
            body,
        )
    }

    /// Lowers a read of the static member keyed `name` of `object` when
    /// `object` names a class ([`Self::materialized_static_member`]); `name`
    /// is the source key, `#n` for a private name, so `C.#n` inside `C`
    /// reads the class's private static as `C.n` reads a public one.
    pub(in crate::lowering) fn static_member_read(
        &mut self,
        object: &Expression<'_>,
        name: &str,
        member_span: oxc::span::Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        // `this.x` in a static method reads the RECEIVER's `x`.
        let receiver = self.static_method_receiver(object);
        if let Some((class_text, class)) = receiver.clone()
            && let Some((field, _own)) = self.class_static_field_named(&class_text, name)
        {
            let span = self.span(member_span.start, member_span.end);
            return Ok(Some(Self::static_dispatch_expr(
                class,
                smelt_hir::StaticMember::Get(field.name),
                Vec::new(),
                field.ty,
                span,
                body,
            )));
        }
        let Some(class_name) = receiver
            .map(|(class_text, _)| class_text)
            .or_else(|| self.static_class_receiver(object))
        else {
            return Ok(None);
        };
        let Some((field, _own)) = self.class_static_field_named(&class_name, name) else {
            // A static getter: the read calls it.
            let Some((getter, ty)) =
                self.static_accessor_of(object, &class_name, name, "__smelt_get_")
            else {
                return Ok(None);
            };
            let span = self.span(member_span.start, member_span.end);
            return self
                .static_accessor_call(getter, Vec::new(), ty, span, body)
                .map(Some);
        };
        let span = self.span(member_span.start, member_span.end);
        if let Some(read) = self.static_field_read(&field, span, body)? {
            return Ok(Some(read));
        }
        let Some(value) = field.value else {
            return Err(SmeltError::native_specialization_adapter_required(
                span,
                "typescript.static-value",
                &format!("static member '{class_name}.{name}' is not a concrete primitive"),
            ));
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::Literal(value),
            ty: field.ty,
            span,
        })))
    }

    /// Returns the materialized final class bound to `name`.
    pub(super) fn materialized_class(
        &self,
        name: &str,
    ) -> Option<&smelt_specialize::ClassDefinition> {
        self.specialization
            .as_ref()?
            .module
            .definitions
            .iter()
            .find(|definition| definition.binding_name == name)
            .and_then(|definition| match &definition.definition {
                smelt_specialize::Definition::Class(class) => Some(class),
                _ => None,
            })
    }

    /// Rejects unresolved adapter requirements before consuming a definition.
    pub(super) fn validate_specialization_adapters(&self, span: Span) -> Result<(), SmeltError> {
        let Some(adapter) = self
            .specialization
            .as_ref()
            .and_then(|data| data.required_adapters.first())
        else {
            return Ok(());
        };
        Err(SmeltError::native_specialization_adapter_required(
            span,
            &adapter.id,
            &adapter.reason,
        ))
    }

    /// Replaces source member declarations with the host-materialized class shape.
    pub(super) fn merge_materialized_class_members(
        &mut self,
        class: &smelt_specialize::ClassDefinition,
        fields: &mut Vec<Field>,
        span: Span,
    ) -> Vec<smelt_hir::StaticField> {
        for materialized in class.fields.iter().filter(|field| !field.is_static) {
            let name = self.intern_source_name(materialized_member_name(&materialized.name));
            let field = Field {
                name,
                ty: self.materialized_static_type(&materialized.ty),
                visibility: materialized_field_visibility(
                    &materialized.name,
                    materialized.is_private,
                ),
                optional: false,
                span: materialized
                    .span
                    .as_ref()
                    .map_or(span, |source| self.materialized_span(source)),
            };
            if let Some(existing) = fields.iter_mut().find(|existing| existing.name == name) {
                *existing = field;
            } else {
                fields.push(field);
            }
        }
        for descriptor in class
            .descriptors
            .iter()
            .filter(|descriptor| !descriptor.is_static)
        {
            let name = self.intern_source_name(materialized_member_name(&descriptor.name));
            if fields.iter().all(|field| field.name != name) {
                fields.push(Field {
                    name,
                    ty: self.materialized_static_type(&descriptor.read_type),
                    visibility: Visibility::Public,
                    optional: false,
                    span,
                });
            }
        }

        let mut static_fields = Vec::new();
        for materialized in class.fields.iter().filter(|field| field.is_static) {
            let value = class
                .static_values
                .get(&materialized.name)
                .copied()
                .or(materialized.default);
            let value_type = value
                .and_then(|value| self.materialized_value(value))
                .map(|node| node.ty.clone());
            let ty = value_type.as_ref().unwrap_or(&materialized.ty);
            static_fields.push(smelt_hir::StaticField {
                name: self.intern_source_name(materialized_member_name(&materialized.name)),
                ty: self.materialized_static_type(ty),
                visibility: materialized_field_visibility(
                    &materialized.name,
                    materialized.is_private,
                ),
                value: value.and_then(|value| self.materialized_literal(value)),
                mutable: false,
                storage: None,
                span: materialized
                    .span
                    .as_ref()
                    .map_or(span, |source| self.materialized_span(source)),
                inherited: None,
            });
        }
        for (name, value) in &class.static_values {
            if static_fields
                .iter()
                .any(|field| source_spelling(&self.ctx.krate, field.name) == Some(name))
            {
                continue;
            }
            let Some(node) = self.materialized_value(*value).cloned() else {
                continue;
            };
            static_fields.push(smelt_hir::StaticField {
                name: self.intern_source_name(name),
                ty: self.materialized_static_type(&node.ty),
                visibility: Visibility::Public,
                value: self.materialized_literal(*value),
                mutable: false,
                storage: None,
                span,
                inherited: None,
            });
        }
        static_fields
    }

    /// Maps materialized instance descriptors back to source getter/setter items.
    ///
    /// Standard auto-accessors without explicit source methods remain ordinary
    /// field storage. A descriptor enters HIR only when at least one concrete
    /// accessor body was lowered from the TypeScript class declaration.
    pub(super) fn merge_materialized_class_descriptors(
        &mut self,
        class: &smelt_specialize::ClassDefinition,
        accessors: &[(smelt_hir::Symbol, MethodDefinitionKind, smelt_hir::ItemId)],
        _span: Span,
    ) -> Vec<smelt_hir::Descriptor> {
        class
            .descriptors
            .iter()
            .filter(|descriptor| !descriptor.is_static)
            .filter_map(|descriptor| {
                let name = self.intern_source_name(materialized_member_name(&descriptor.name));
                let getter = accessors
                    .iter()
                    .find(|(candidate, kind, _)| {
                        *candidate == name && *kind == MethodDefinitionKind::Get
                    })
                    .map(|(_, _, item)| *item);
                let setter = accessors
                    .iter()
                    .find(|(candidate, kind, _)| {
                        *candidate == name && *kind == MethodDefinitionKind::Set
                    })
                    .map(|(_, _, item)| *item);
                (getter.is_some() || setter.is_some()).then(|| smelt_hir::Descriptor {
                    name,
                    read_ty: self.materialized_static_type(&descriptor.read_type),
                    write_ty: descriptor
                        .write_type
                        .as_ref()
                        .map(|ty| self.materialized_static_type(ty)),
                    getter,
                    setter,
                    data_descriptor: descriptor.data_descriptor,
                    is_static: false,
                    value_fields: Vec::new(),
                })
            })
            .collect()
    }

    /// Converts one manifest type without routing concrete shapes through unknown.
    fn materialized_static_type(&mut self, ty: &smelt_specialize::StaticType) -> smelt_hir::TypeId {
        let lowered = match ty {
            smelt_specialize::StaticType::Null => Type::NULL,
            smelt_specialize::StaticType::Undefined => Type::UNDEFINED,
            smelt_specialize::StaticType::Bool => Type::Bool,
            smelt_specialize::StaticType::Int | smelt_specialize::StaticType::Float => Type::Float,
            smelt_specialize::StaticType::String => Type::String,
            smelt_specialize::StaticType::Bytes => {
                Type::List(self.ctx.krate.types.intern(Type::Float))
            }
            smelt_specialize::StaticType::List(item) | smelt_specialize::StaticType::Set(item) => {
                let item = self.materialized_static_type(item);
                if matches!(ty, smelt_specialize::StaticType::Set(_)) {
                    Type::Set(item)
                } else {
                    Type::List(item)
                }
            }
            smelt_specialize::StaticType::Tuple(items) => Type::Tuple(
                items
                    .iter()
                    .map(|item| self.materialized_static_type(item))
                    .collect(),
            ),
            smelt_specialize::StaticType::Dict(key, value) => Type::Dict(
                self.materialized_static_type(key),
                self.materialized_static_type(value),
            ),
            smelt_specialize::StaticType::Named(name) => Type::Class {
                name: self.intern_type_name(name.rsplit('.').next().unwrap_or(name)),
                args: Vec::new(),
            },
            smelt_specialize::StaticType::Function(signature) => Type::Function(FunctionType {
                rest: signature.parameters.iter().position(|parameter| {
                    matches!(
                        parameter.kind,
                        smelt_specialize::ParameterKind::VariadicPositional
                    )
                }),
                is_async: signature.is_async,
                may_throw: signature.throws,
                ..FunctionType::new(
                    signature
                        .parameters
                        .iter()
                        .map(|parameter| self.materialized_static_type(&parameter.ty))
                        .collect(),
                    self.materialized_static_type(&signature.return_type),
                )
            }),
            // The manifest marks an intentional dynamic-metadata / source
            // `unknown` boundary; record it rather than interning silently.
            smelt_specialize::StaticType::DynamicMetadata => {
                return self.erase(ErasureReason::DynamicMetadata);
            }
        };
        self.ctx.krate.types.intern(lowered)
    }

    /// Converts a primitive graph node to a HIR literal.
    fn materialized_literal(&self, value: smelt_specialize::ValueId) -> Option<Literal> {
        match &self.materialized_value(value)?.value {
            smelt_specialize::GraphValueKind::Null => Some(Literal::None),
            smelt_specialize::GraphValueKind::Undefined => Some(Literal::Undefined),
            smelt_specialize::GraphValueKind::Bool(value) => Some(Literal::Bool(*value)),
            smelt_specialize::GraphValueKind::Int(value) => {
                value.parse::<f64>().ok().map(Literal::Float)
            }
            smelt_specialize::GraphValueKind::Float(value) => Some(Literal::Float(*value)),
            smelt_specialize::GraphValueKind::String(value) => Some(Literal::String(value.clone())),
            _ => None,
        }
    }

    /// Returns one graph node by stable identity.
    fn materialized_value(
        &self,
        value: smelt_specialize::ValueId,
    ) -> Option<&smelt_specialize::GraphValue> {
        self.specialization
            .as_ref()?
            .values
            .iter()
            .find(|node| node.id == value)
    }

    /// Maps a manifest span into the current source file.
    fn materialized_span(&self, span: &smelt_specialize::SourceSpan) -> Span {
        Span::new(self.file_id, span.start, span.end)
    }
}

/// Converts standard-decorator private names to the frontend's field spelling.
pub(super) fn materialized_member_name(name: &str) -> &str {
    name.strip_prefix('#').unwrap_or(name)
}

/// Visibility of a materialized descriptor field.
///
/// A descriptor keeps the source spelling of the member name, so a `#name`
/// field is recognizable as an ECMAScript *private name*: it is not an own
/// property of the instance and must stay out of every erased view
/// ([`Visibility::Hidden`]). A `private`/`protected` modifier, in contrast, is
/// only a compile-time restriction over a real own property, so it lowers to
/// [`Visibility::Private`] and stays observable at runtime.
fn materialized_field_visibility(name: &str, is_private: bool) -> Visibility {
    if name.starts_with('#') {
        Visibility::Hidden
    } else if is_private {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

#[cfg(test)]
mod tests {
    use super::source_is_function_expression;

    /// A span is a function expression by its syntax, not by a text prefix.
    #[test]
    fn function_expression_is_read_from_the_syntax() {
        assert!(source_is_function_expression(
            "function (value) { return value; }"
        ));
        assert!(source_is_function_expression("  function named() {}"));
        assert!(
            !source_is_function_expression("functionName => functionName + 1"),
            "an arrow whose parameter starts with `function`"
        );
        assert!(!source_is_function_expression("(value) => value"));
        assert!(
            !source_is_function_expression("function () {} + 1"),
            "a larger expression"
        );
        assert!(
            source_is_function_expression(
                "function (this: any, name: string): string {\n    return name;\n};\n"
            ),
            "a span that runs on to the end of its statement"
        );
        assert!(
            !source_is_function_expression("function () {}; other()"),
            "a second statement"
        );
        assert!(
            !source_is_function_expression("function () {}, 1"),
            "a sequence expression"
        );
    }
}

/// How one half of a static accessor is called.
#[derive(Debug, Clone, Copy)]
pub(in crate::lowering) enum StaticAccessor {
    /// The static method's item.
    Item(smelt_hir::ItemId),
    /// The static method of the class `this` is in a static method, or of a
    /// class whose bodies are being lowered.
    Dispatch {
        /// The class the call names; `None` for `this`.
        receiver: Option<smelt_hir::Symbol>,
        /// The class that has the method.
        class: smelt_hir::Symbol,
        /// The method's name.
        method: smelt_hir::Symbol,
    },
}

/// Where a static-member write (`Class.x = v`, `Class.x += v`, `Class.x++`)
/// lands; see [`ModuleBuilder::static_field_write_storage`].
#[derive(Debug, Clone, Copy)]
pub(in crate::lowering) enum StaticWriteTarget {
    /// A mutable global: a static the class declares, or a lifted module
    /// variable.
    Global {
        /// The [`smelt_hir::Item::MutableGlobal`] holding the value.
        item: smelt_hir::ItemId,
        /// The global's type, read once where the target is built so a
        /// consumer never looks the item up again.
        ty: smelt_hir::TypeId,
    },
    /// A mutable static the class inherits, written through its setter (which
    /// makes the value the class's own) and read through its getter.
    Inherited {
        /// The class's accessor pair.
        access: smelt_hir::InheritedStaticAccess,
        /// The static's type.
        ty: smelt_hir::TypeId,
    },
    /// A static accessor pair (`static get x()` / `static set x(v)`), written
    /// through its setter and read through its getter (see
    /// [`ModuleBuilder::static_accessor`]).
    Accessor {
        /// The getter's static method, when the class declares one.
        getter: Option<StaticAccessor>,
        /// The setter's static method.
        setter: StaticAccessor,
        /// The accessor's value type.
        ty: smelt_hir::TypeId,
    },
    /// A static of the receiver class of the static method being lowered
    /// (`this.x = v`), written and read through `ExprKind::StaticDispatch`.
    Receiver {
        /// The static method's class, which bounds the receiver.
        class: smelt_hir::Symbol,
        /// The static's name.
        field: smelt_hir::Symbol,
        /// The static's type.
        ty: smelt_hir::TypeId,
    },
}

impl StaticWriteTarget {
    /// The type of the value the target holds.
    pub(in crate::lowering) const fn ty(&self) -> smelt_hir::TypeId {
        match self {
            Self::Global { ty, .. }
            | Self::Inherited { ty, .. }
            | Self::Accessor { ty, .. }
            | Self::Receiver { ty, .. } => *ty,
        }
    }
}
