//! A module namespace used as a value (design decision D2,
//! `docs/design/record-identity.md` §5 step 4).
//!
//! # The rule
//!
//! `import * as NS from "./m"` binds the module's namespace object. A member
//! read (`NS.x`, `NS.f(..)`) resolves statically to the export and never
//! needs the object. Every other use takes the object as a value: passing
//! `NS` on, `Object.keys(NS)`, `NS[k]` with a key of a literal-union type,
//! `typeof NS` as a parameter type. Such a value is a plain struct of the
//! module's value exports, one field per export in the namespace's own key
//! order (export names sorted by code unit, ES2015 §9.4.6). The module has one,
//! built where it is first used (`module_init::identity_slots`), as JavaScript
//! has one namespace object per module:
//!
//! ```ts
//! // m.ts
//! export const alpha = 1;
//! export function gamma(x: number): number { return x * 3; }
//! // main.ts
//! import * as NS from "./m";
//! use(NS);                        // MNamespace { alpha: 1.0, gamma: <fn> }
//! ```
//!
//! A hand port writes the same thing: a struct of the module's constants and
//! function pointers. The fields are typed by the exports' own types, so no
//! value of the namespace is erased; `Object.keys` of a namespace value is
//! the constant list of its export names (`object_projection_call`), and an
//! index by a literal-union key reads the struct's field by a typed match, as
//! for any record.
//!
//! # Why a copy is exact
//!
//! A namespace's properties are live bindings. A `const`, a function and a
//! `let` nothing reassigns can never change, so a copy taken when the object is
//! first used reads what the live binding would. A module-level `let`/`var` that is
//! reassigned (a lifted mutable global, `HirCtx::reassignable_globals`)
//! could change after the copy, so a namespace value of a module exporting one
//! is refused with a diagnostic naming the binding; its member reads
//! (`NS.counter`) stay live reads of the global. Writes through `NS` are a type
//! error in TypeScript already.
//!
//! # A module code asks for
//!
//! `import("./m")` and an `import * as NS` of the same module give one object,
//! whose members are read off the module wherever the object is
//! (`crate::loaded_modules`). So what is handed on is a struct without fields
//! that only stands for it, `MModule`. The struct of the exports is still what
//! the added import is as a value.
//!
//! When that struct has to become a value of another type inside a promise, a
//! function or a collection (`LoadedModules::is_object`), `MModule` has the
//! exports as its fields, and the promise builds it once the module is
//! evaluated. A class is a field of the erased type then, as in any object
//! literal, and so is a generic function.
//!
//! # What keeps the erased fallback
//!
//! A namespace whose value exports include a class, a generic function or a
//! nested namespace (`export * as Q`), none of which a struct field can hold
//! as its own type yet, keeps the previous erased placeholder.

use std::hash::{Hash as _, Hasher as _};

use smelt_hir::{
    Body, ClosureExpr, ClosureThis, Expr, ExprKind, Field, FunctionType, Item, Literal, Type,
    Visibility,
};

use super::ModuleBuilder;
use crate::SmeltError;
use crate::context::{IdentitySlotKey, ModuleKey};
use crate::lowering::decls::types_iface::StructuralMembers;
use crate::lowering::resolve::ValueBinding;
use smelt_hir::ErasureReason;

/// One property of a namespace: its name and the item it exports, or `None` for
/// [`ES_MODULE_MARK`].
type NamespaceMember = (String, Option<smelt_hir::ItemId>);

/// The property `require` adds to the namespace of a module.
const ES_MODULE_MARK: &str = "__esModule";

impl ModuleBuilder<'_> {
    /// The value exports of the namespace bound to `namespace`, sorted by
    /// name, or `None` when the namespace holds another one or nothing. Refuses
    /// a reassignable binding.
    fn namespace_value_members(
        &self,
        namespace: &str,
        span: smelt_hir::Span,
    ) -> Result<Option<Vec<NamespaceMember>>, SmeltError> {
        let prefix = format!("{namespace}.");
        let mut members = Vec::new();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "the members are sorted by name below"
        )]
        for (key, item) in &self.items {
            let Some(name) = key.strip_prefix(&prefix) else {
                continue;
            };
            // A nested namespace re-exported through this one.
            if name.contains('.') {
                return Ok(None);
            }
            match self.item_ref(*item) {
                Item::Interface(_) | Item::TypeAlias(_) => {}
                Item::Function(_) | Item::Const(_) | Item::Class(_) => {
                    members.push((name.to_owned(), Some(*item)));
                }
                Item::MutableGlobal(_) if self.ctx.reassignable_globals.contains(item) => {
                    return Err(Self::reassigned_member(namespace, name, span));
                }
                Item::MutableGlobal(_) => members.push((name.to_owned(), Some(*item))),
            }
        }
        if members.is_empty() {
            return Ok(None);
        }
        if self.has_es_module_mark(namespace) {
            members.push((ES_MODULE_MARK.to_owned(), None));
        }
        members.sort_by(|(left, _), (right, _)| left.cmp(right));
        Ok(Some(members))
    }

    /// Whether the namespace bound to `namespace` has the property
    /// `__esModule`, which `require` adds for a module with a default export.
    fn has_es_module_mark(&self, namespace: &str) -> bool {
        let graph = &self.ctx.module_graph;
        let required = self.ctx.loaded_modules.required_by_name(namespace);
        graph.has_es_module_mark(&self.module_key, namespace)
            || required.is_some_and(|module| graph.has_default(module))
    }

    /// The names of the properties of the namespace bound to `namespace`, in its
    /// key order. Refuses a reassignable binding, and a namespace in it that is
    /// no value (see the module docs).
    fn object_members(
        &mut self,
        namespace: &str,
        span: smelt_hir::Span,
    ) -> Result<Vec<String>, SmeltError> {
        let Some(module) = self.loaded_namespace(namespace) else {
            let members = self.namespace_value_members(namespace, span)?;
            return Ok((members.into_iter().flatten().map(|(name, _)| name)).collect());
        };
        // All that can be read off the module, a namespace or an enum included.
        let mut members = Vec::new();
        for (name, _) in self.ctx.module_graph.namespace_exports(&module) {
            let path = format!("{namespace}.{name}");
            let item = self.items.get(&path);
            if let Some(item) = item
                && self.ctx.reassignable_globals.contains(item)
            {
                return Err(Self::reassigned_member(namespace, &name, span));
            }
            if self.names_import_namespace(&path) {
                if self.namespace_value_type(&path, span)?.is_none() {
                    return Err(SmeltError::unsupported(
                        span,
                        format!(
                            "a module handed on as a value of another type, with an exported \
                             namespace `{name}` that holds a class, a generic function or \
                             another namespace"
                        ),
                    ));
                }
                members.push(name);
                continue;
            }
            // The items of an enum's name are its types.
            let is_value = matches!(self.resolve_value(&path), ValueBinding::Enum(_))
                || item.is_some_and(|item| {
                    !matches!(
                        self.item_ref(*item),
                        Item::Interface(_) | Item::TypeAlias(_)
                    )
                });
            if is_value {
                members.push(name);
            }
        }
        members.sort();
        Ok(members)
    }

    /// The refusal of a namespace value whose binding `name` is reassigned.
    fn reassigned_member(namespace: &str, name: &str, span: smelt_hir::Span) -> SmeltError {
        SmeltError::unsupported(
            span,
            format!(
                "`{namespace}` is used as a value, but its module exports the mutable binding \
                 `{name}` (`export let`): a namespace value is a copy of the module's exports \
                 and would not see a later reassignment of `{name}`. Read it as \
                 `{namespace}.{name}`, or declare it `const`."
            ),
        )
    }

    /// The struct type of the namespace bound to `namespace` (`typeof NS`, and
    /// the type of its value), registering the struct on first use, or `None`
    /// when the namespace keeps the erased fallback.
    pub(in crate::lowering) fn namespace_value_type(
        &mut self,
        namespace: &str,
        span: smelt_hir::Span,
    ) -> Result<Option<smelt_hir::TypeId>, SmeltError> {
        if !self.names_import_namespace(namespace) {
            return Ok(None);
        }
        if let Some(module) = self.loaded_namespace(namespace) {
            return Ok(Some(self.loaded_namespace_type(&module)));
        }
        let Some(members) = self.namespace_value_members(namespace, span)? else {
            return Ok(None);
        };
        let mut fields = Vec::with_capacity(members.len());
        for (name, item) in &members {
            let ty = match item.map(|item| (item, self.item_ref(item))) {
                None => self.ctx.krate.types.intern(Type::Bool),
                Some((_, Item::Const(constant))) => constant.ty,
                Some((_, Item::MutableGlobal(global))) => global.ty,
                Some((_, Item::Function(function))) if !function.type_params.is_empty() => {
                    return Ok(None);
                }
                Some((item, Item::Function(_))) => self.item_expr_type(item, span)?,
                Some(_) => return Ok(None),
            };
            if matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown)) {
                return Ok(None);
            }
            fields.push(Field {
                name: self.intern_source_name(name),
                ty,
                visibility: Visibility::Public,
                optional: false,
                span,
            });
        }
        let name = self.namespace_struct_name(namespace, &fields);
        let keys = members.into_iter().map(|(key, _)| key).collect();
        self.ctx.namespace_structs.insert(name, keys);
        Ok(Some(self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        })))
    }

    /// The module that `namespace` is the namespace of, when code asks for that
    /// module: a namespace import the source spells, or, when what stands for
    /// the namespace has its members, one added to read it.
    fn loaded_namespace(&self, namespace: &str) -> Option<ModuleKey> {
        let added = crate::loaded_modules::is_loaded_namespace(namespace);
        let loaded = &self.ctx.loaded_modules;
        self.ctx
            .module_graph
            .namespace_named(&self.module_key, namespace)
            .filter(|module| loaded.contains(module) && (!added || loaded.is_object(module)))
    }

    /// The type that stands for the namespace of `module`, which code asks for.
    pub(in crate::lowering) fn loaded_namespace_type(
        &mut self,
        module: &ModuleKey,
    ) -> smelt_hir::TypeId {
        let minted = smelt_hir::SynthesizedName::new(crate::loaded_modules::stand_in_name(module));
        let name = self.intern_synthesized_type_name(&minted);
        if self.find_interface(name).is_none() {
            let item = self.register_callable_object_interface(
                name,
                minted.as_str(),
                Vec::new(),
                StructuralMembers::default(),
                self.span(0, 0),
            );
            self.items.insert(minted.as_str().to_owned(), item);
        }
        self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    /// The module `import` asks for, when the crate has it.
    fn loaded_module(&self, import: &oxc::ast::ast::ImportExpression<'_>) -> Option<ModuleKey> {
        let oxc::ast::ast::Expression::StringLiteral(source) = &import.source else {
            return None;
        };
        self.ctx
            .module_graph
            .resolve_specifier(
                &self.module_key,
                &crate::lowering::js_str_text(source.value),
                crate::loaded_modules::asked_by(import),
            )
            .filter(|module| self.ctx.module_files.contains_key(module))
    }

    /// Lower `import("./m")`, or a `require("./m")` (`crate::commonjs_modules`).
    pub(in crate::lowering) fn import_expression(
        &mut self,
        import: &oxc::ast::ast::ImportExpression<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(import.span.start, import.span.end);
        if let Some(promise) = self.import_without_a_file(import, span, body)? {
            return Ok(promise);
        }
        let asked_for = self
            .loaded_module(import)
            .and_then(|module| Some((*self.ctx.module_files.get(&module)?, module)));
        let Some((file, module)) = asked_for else {
            let reason = match &import.source {
                oxc::ast::ast::Expression::StringLiteral(source) => format!(
                    "`{}`, which exists and is not in the crate",
                    crate::lowering::js_str_text(source.value)
                ),
                _ => "a specifier that is not a literal".to_owned(),
            };
            let form = if crate::loaded_modules::evaluates_here(import) {
                "require"
            } else {
                "import"
            };
            return Err(SmeltError::unsupported(
                span,
                format!("`{form}(..)` of {reason}"),
            ));
        };
        if crate::loaded_modules::evaluates_here(import) {
            let evaluated = body.push_expr(Expr {
                kind: ExprKind::AsyncOp {
                    op: smelt_hir::AsyncOp::EvaluateModule(file),
                    args: Vec::new(),
                },
                ty: self.ctx.krate.types.intern(Type::UNDEFINED),
                span,
            });
            if !crate::loaded_modules::gives_required(import) {
                return Ok(evaluated);
            }
            let ty = self.loaded_namespace_type(&module);
            return self.lower_in_place(body, span, |this, body| {
                this.push_stmt_to_sink(body, smelt_hir::Stmt::Expr(evaluated));
                let object = this
                    .ctx
                    .loaded_modules
                    .import_name(&module)
                    .filter(|_| this.ctx.loaded_modules.is_object(&module));
                match object {
                    Some(name) => this.namespace_object((&name, Some(file)), ty, span, body),
                    None => Ok(Self::stand_in(ty, span, body)),
                }
            });
        }
        let ty = self.loaded_namespace_type(&module);
        let namespace = match self.ctx.loaded_modules.import_name(&module) {
            Some(name) if self.ctx.loaded_modules.is_object(&module) => {
                let mut built = Body::new(None, span);
                let object = self.namespace_object((&name, Some(file)), ty, span, &mut built)?;
                if let Some(root) = built.blocks.first_mut() {
                    root.tail = Some(object);
                }
                self.object_builder(built, ty, span, body)
            }
            _ => body.push_expr(Expr {
                kind: ExprKind::DictLit(Vec::new()),
                ty,
                span,
            }),
        };
        Ok(body.push_expr(Expr {
            kind: ExprKind::AsyncOp {
                op: smelt_hir::AsyncOp::ImportModule(file),
                args: vec![namespace],
            },
            ty: self.ctx.krate.types.intern(Type::Future(ty)),
            span,
        }))
    }

    /// Lower an `import(..)` of a module that is no file: a built-in one, which
    /// is there already, or one that does not exist, which rejects. `None` for
    /// any other.
    fn import_without_a_file(
        &mut self,
        import: &oxc::ast::ast::ImportExpression<'_>,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let oxc::ast::ast::Expression::StringLiteral(source) = &import.source else {
            return Ok(None);
        };
        let specifier = crate::lowering::js_str_text(source.value);
        let evaluates_here = crate::loaded_modules::evaluates_here(import);
        let gives_required = crate::loaded_modules::gives_required(import);
        let absent = self
            .ctx
            .module_graph
            .absent(&self.module_key, &specifier)
            .cloned();
        let (op, settled) = if let Some(module) = crate::loaded_modules::built_in(&specifier) {
            if evaluates_here && !gives_required {
                return Ok(Some(body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Undefined),
                    ty: self.ctx.krate.types.intern(Type::UNDEFINED),
                    span,
                })));
            }
            if self.ctx.loaded_modules.is_object(&module) {
                return Err(SmeltError::unsupported(
                    span,
                    format!(
                        "the built-in module `{specifier}` handed on as a value of another type"
                    ),
                ));
            }
            let ty = self.loaded_namespace_type(&module);
            let namespace = Self::stand_in(ty, span, body);
            if gives_required {
                return Ok(Some(namespace));
            }
            (smelt_hir::AsyncOp::Resolve, namespace)
        } else if evaluates_here {
            let thrown = absent.and_then(|absent| absent.required);
            return Ok(thrown.map(|thrown| self.throw_absent(&thrown, span, body)));
        } else if let Some(rejected) = absent.and_then(|absent| absent.imported) {
            let error = self.absent_error(&rejected, span, body);
            (smelt_hir::AsyncOp::Reject, error)
        } else {
            return Ok(None);
        };
        let now = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::Float(0.0)),
            ty: self.ctx.krate.types.intern(Type::Float),
            span,
        });
        let ty = Type::Future(Self::expr_ty(body, settled));
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::AsyncOp {
                op,
                args: vec![now, settled],
            },
            ty: self.ctx.krate.types.intern(ty),
            span,
        })))
    }

    /// A value without content that stands for a namespace, of its type `ty`.
    fn stand_in(
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        body.push_expr(Expr {
            kind: ExprKind::DictLit(Vec::new()),
            ty,
            span,
        })
    }

    /// The error Node gives for a module that does not exist.
    fn absent_error(
        &mut self,
        error: &crate::AbsentError,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let string = self.ctx.krate.types.intern(Type::String);
        let mut text = |value: &str| {
            body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(value.to_owned())),
                ty: string,
                span,
            })
        };
        let (message, code) = (text(&error.message), text(error.code));
        let importer = error.required_by.as_deref().map(text);
        let mut added = vec![("code", code)];
        if let Some(importer) = importer {
            let stack = body.push_expr(Expr {
                kind: ExprKind::ListLit(vec![importer]),
                ty: self.ctx.krate.types.intern(Type::List(string)),
                span,
            });
            added.push(("requireStack", stack));
        }
        self.error_object_with(message, &added, span, body)
    }

    /// The call of a function that throws `error`, where a `require` of a
    /// module that does not exist stands.
    fn throw_absent(
        &mut self,
        error: &crate::AbsentError,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let mut thrower = Body::new(None, span);
        let error = self.absent_error(error, span, &mut thrower);
        thrower.push_stmt(smelt_hir::Stmt::Throw(error));
        let never = self.ctx.krate.types.intern(Type::Never);
        let callee = self.nullary_function(thrower, never, true, span, body);
        body.push_expr(Expr {
            kind: ExprKind::ClosureCall {
                callee,
                args: Vec::new(),
            },
            ty: never,
            span,
        })
    }

    /// The function whose body is `built`, which gives a value of the type `ty`.
    fn object_builder(
        &mut self,
        built: Body,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        self.nullary_function(built, ty, false, span, body)
    }

    /// The function without parameters whose body is `built`, which gives a
    /// value of the type `ty`, or throws when `may_throw`.
    fn nullary_function(
        &mut self,
        built: Body,
        ty: smelt_hir::TypeId,
        may_throw: bool,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let function = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: Vec::new(),
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty: ty,
            is_async: false,
            may_throw,
        }));
        let built = self.ctx.krate.push_body(built);
        body.push_expr(Expr {
            kind: ExprKind::Closure(ClosureExpr {
                params: Vec::new(),
                rest: None,
                required_params: None,
                return_ty: ty,
                captures: Vec::new(),
                body: built,
                name: None,
                length: None,
                function_item: None,
                this_binding: ClosureThis::Own,
                span,
            }),
            ty: function,
            span,
        })
    }

    /// The literal that builds the namespace bound to `namespace` as a value of
    /// the type `ty`, with its `members`. A type that stands for the namespace of
    /// a module code asks for gets its fields here.
    fn namespace_literal(
        &mut self,
        namespace: &str,
        members: Vec<String>,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let place = oxc::span::Span::new(span.start, span.end);
        let (mut entries, mut fields) = (Vec::new(), Vec::new());
        for name in &members {
            let value = if name == ES_MODULE_MARK {
                body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::Bool(true)),
                    ty: self.ctx.krate.types.intern(Type::Bool),
                    span,
                })
            } else {
                self.namespace_member_read(namespace, name, place, body)?
            };
            let generic = self
                .items
                .get(&format!("{namespace}.{name}"))
                .is_some_and(|item| {
                    matches!(self.item_ref(*item), Item::Function(function) if !function.type_params.is_empty())
                });
            fields.push(Field {
                name: self.intern_source_name(name),
                ty: if generic {
                    self.erase_with(ErasureReason::UnfilledGeneric, "generic export")
                } else {
                    Self::expr_ty(body, value)
                },
                visibility: Visibility::Public,
                optional: false,
                span,
            });
            let key = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(name.clone())),
                ty: self.ctx.krate.types.intern(Type::String),
                span,
            });
            entries.push((key, value));
        }
        if let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty).cloned()
            && !self.ctx.namespace_structs.contains_key(&name)
        {
            for item in &mut self.ctx.krate.items {
                if let Item::Interface(interface) = item
                    && interface.name == name
                {
                    interface.fields.clone_from(&fields);
                }
            }
            self.ctx.namespace_structs.insert(name, members);
        }
        Ok(body.push_expr(Expr {
            kind: ExprKind::DictLit(entries),
            ty,
            span,
        }))
    }

    /// The struct named for the namespace `namespace` with `fields`: the
    /// module's name in Pascal case (`PatternsNamespace` for
    /// `import * as P from "./patterns"`), registered once. A second module of
    /// the same name with other exports takes a name suffixed by a hash of its
    /// fields.
    fn namespace_struct_name(&mut self, namespace: &str, fields: &[Field]) -> smelt_hir::Symbol {
        let module = match self.imports.imported_name(namespace) {
            Some(imported) if imported != "*" => imported.to_owned(),
            _ => self.imports.import_source(namespace).map_or_else(
                || crate::loaded_modules::export_name(namespace).to_owned(),
                |source| {
                    let file = source.rsplit('/').next().unwrap_or(source);
                    let stem = file.split('.').next().unwrap_or(file);
                    if stem.is_empty() || stem == "index" {
                        source
                            .trim_end_matches(file)
                            .trim_end_matches('/')
                            .rsplit('/')
                            .next()
                            .filter(|dir| !dir.is_empty() && *dir != ".." && *dir != ".")
                            .unwrap_or(namespace)
                            .to_owned()
                    } else {
                        stem.to_owned()
                    }
                },
            ),
        };
        let pascal = crate::loaded_modules::pascal_name(&module);
        let same_fields = |existing: &[Field]| {
            existing.len() == fields.len()
                && existing
                    .iter()
                    .zip(fields)
                    .all(|(left, right)| left.name == right.name && left.ty == right.ty)
        };
        let mut minted = smelt_hir::SynthesizedName::new(format!("{pascal}Namespace"));
        let mut symbol = self.intern_synthesized_type_name(&minted);
        if let Some(existing) = self.find_interface(symbol) {
            if same_fields(&existing.fields) {
                return symbol;
            }
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            for field in fields {
                crate::lowering::support::source_spelling(&self.ctx.krate, field.name)
                    .hash(&mut hasher);
                field.ty.hash(&mut hasher);
            }
            minted = smelt_hir::SynthesizedName::new(format!(
                "{pascal}Namespace{:08x}",
                hasher.finish() & 0xffff_ffff
            ));
            symbol = self.intern_synthesized_type_name(&minted);
            if self.find_interface(symbol).is_some() {
                return symbol;
            }
        }
        let item = self.register_callable_object_interface(
            symbol,
            minted.as_str(),
            Vec::new(),
            StructuralMembers {
                fields: fields.to_vec(),
                ..Default::default()
            },
            self.span(0, 0),
        );
        self.items.insert(minted.as_str().to_owned(), item);
        symbol
    }

    /// The namespace bound to `namespace` as a value: its struct of the module's
    /// exports (see the module docs). `None` keeps the caller's fallback.
    pub(in crate::lowering) fn namespace_value_expression(
        &mut self,
        namespace: &str,
        start: u32,
        end: u32,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let span = self.span(start, end);
        let Some(ty) = self.namespace_value_type(namespace, span)? else {
            return Ok(None);
        };
        if let Some(module) = self.loaded_namespace(namespace)
            && !self.ctx.loaded_modules.is_object(&module)
        {
            return Ok(Some(body.push_expr(Expr {
                kind: ExprKind::DictLit(Vec::new()),
                ty,
                span,
            })));
        }
        let file = self
            .ctx
            .module_graph
            .namespace_named(&self.module_key, namespace)
            .and_then(|module| self.ctx.module_files.get(&module).copied());
        self.namespace_object((namespace, file), ty, span, body)
            .map(Some)
    }

    /// The one namespace object of the module `file`, bound to `namespace` here,
    /// as a value of the type `ty`: the module's identity slot
    /// (`module_init::identity_slots`), built where it is first read.
    fn namespace_object(
        &mut self,
        (namespace, file): (&str, Option<smelt_hir::FileId>),
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        // Refused here, before there is a slot to fill.
        let members = self.object_members(namespace, span)?;
        let Some(file) = file else {
            return self.namespace_literal(namespace, members, ty, span, body);
        };
        let marked = self.has_es_module_mark(namespace);
        let name = match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, .. }) => self.ctx.krate.symbols.get(*name),
            _ => None,
        }
        .unwrap_or(namespace)
        .to_owned();
        self.identity_slot_read(
            IdentitySlotKey::Module(file, marked),
            &name,
            Some(ty),
            span,
            body,
            |this, init| this.namespace_literal(namespace, members, ty, span, init),
        )
    }

    /// `Object.keys(value)` of a namespace value: the constant list of its
    /// export names, in the namespace's key order. `None` for a value of any
    /// other type.
    pub(in crate::lowering) fn namespace_keys_expression(
        &mut self,
        value_ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(value_ty) else {
            return None;
        };
        let keys = self.ctx.namespace_structs.get(name)?.clone();
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let items = keys
            .into_iter()
            .map(|key| {
                body.push_expr(Expr {
                    kind: ExprKind::Literal(Literal::String(key)),
                    ty: string_ty,
                    span,
                })
            })
            .collect();
        let ty = self.ctx.krate.types.intern(Type::List(string_ty));
        Some(body.push_expr(Expr {
            kind: ExprKind::ListLit(items),
            ty,
            span,
        }))
    }
}
