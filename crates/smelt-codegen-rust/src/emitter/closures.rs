//! Closure rendering engine: emits Rust closure literals and their block/match bodies for MIR closures, including extra-parameter adapters, await detection, and closure operand text.

use super::bound_functions::BoundTarget;
use super::catch_region::RegionStart;
use super::*;
use crate::rust::RustExpr;

use local_binding::{CellUpgrade, LocalBinding, SELF_CAPTURE_NAME, SharedCell};
use smelt_hir::FunctionType;
use std::borrow::Cow;

/// A rendered closure literal.
struct RenderedClosure {
    /// The closure expression.
    text: String,
    /// Whether the text already binds its captures: it is `move` or wrapped in a
    /// block that clones them. A caller that hands the closure out binds them
    /// otherwise.
    binds_captures: bool,
    /// The cycle edges its captures own (`cycle_capture`), recorded when the
    /// closure becomes a function value.
    cycle_edges: Vec<String>,
}

impl FunctionEmitter<'_> {
    /// The MIR closure an `Rvalue::Closure` names.
    pub(super) fn mir_closure(&self, id: smelt_mir::ClosureId) -> Result<&MirClosure, EmitError> {
        self.mir
            .closures
            .get(id_index(id.0, "closure id does not fit usize")?)
            .ok_or_else(|| EmitError::new("closure rvalue references an unknown closure"))
    }

    /// Converts a non-escaping MIR closure into a Rust closure literal.
    pub(super) fn closure_expr(&self, id: smelt_mir::ClosureId) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(
            self.closure_text_with_extra_params(id, &[], &[], None, &|_, _| false)?
                .text,
        ))
    }

    /// A selector used once as a borrowed callback can read the field out of
    /// the caller's record. Keep the closure emitter in charge of field access,
    /// ownership of the result, and the invocation prelude.
    pub(super) fn borrowed_selector_expr(
        &self,
        id: smelt_mir::ClosureId,
    ) -> Result<RustExpr, EmitError> {
        let closure = self.closure_text_with_extra_params(id, &[], &[], None, &|_, _| true)?;
        Ok(RustExpr::loose(format!("&{}", closure.text)))
    }

    /// Whether a contextual `target_ty` re-types a closure parameter whose own
    /// MIR local (`local_ty`) dropped an optional wrapper.
    ///
    /// This is true when `target_ty` is `Optional(inner)` and either:
    /// * `inner` is (structurally) the same type as the flat `local_ty` — the
    ///   source spelled the param optional (`x?: T`) but the closure body's own
    ///   local is the bare `T`; or
    /// * the closure body already erased the param to `Unknown`, in which case
    ///   the body treats it dynamically and unwrapping any optional erased
    ///   contextual value is lossless.
    ///
    /// Restricting to these cases keeps the emitted body rebind a lossless
    /// `unwrap_or`, so we never re-type a parameter whose contextual type is a
    /// genuinely different shape (which would break the body).
    pub(super) fn optional_target_matches_flat_local(
        &self,
        target_ty: TypeId,
        local_ty: TypeId,
    ) -> bool {
        let Some(Type::Optional(inner, _)) = self.mir.types.get(target_ty) else {
            return false;
        };
        *inner == local_ty
            || self.mir.types.get(*inner) == self.mir.types.get(local_ty)
            || matches!(self.mir.types.get(local_ty), Some(Type::Unknown))
    }

    /// Converts a MIR closure into a Rust closure literal shaped for `dest_ty`.
    pub(super) fn closure_expr_for_type(
        &self,
        id: smelt_mir::ClosureId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A JS callback often accepts fewer arguments than the contextual
        // function type provides (e.g. `.map(value => ...)` is called with
        // `(value, index, array)`). The emitted closure appends one ignored
        // parameter per surplus contextual argument; capture the *types* of
        // those surplus parameters so the emitted `_arg{i}` can be annotated
        // (an unannotated ignored param is uninferable — E0282 — when the
        // closure is stored behind an `Rc`/`dyn Fn` that erases its signature).
        // The contextual callback type also decides which parameters are passed by
        // shared reference (`callback_param_is_shared_reference`). The closure's own
        // MIR locals cannot answer that -- it is a property of the `dyn Fn` the
        // closure is being cast to -- so the type travels with the param lists.
        let target_function: Option<FunctionType> = match self.mir.types.get(dest_ty) {
            Some(Type::Function(function)) => Some(function.clone()),
            _ => None,
        };
        let extra_param_tys: Vec<TypeId> = match self.mir.types.get(dest_ty) {
            Some(Type::Function(function)) => {
                let closure = self.mir_closure(id)?;
                function
                    .params
                    .iter()
                    .skip(closure.params.len())
                    .copied()
                    .collect()
            }
            _ => Vec::new(),
        };
        let has_captures = !self.mir_closure(id)?.captures.is_empty();
        let target_return_ty = match self.mir.types.get(dest_ty) {
            Some(Type::Function(function)) => Some(function.return_ty),
            _ => None,
        };
        // In a copy of a base's method the destination is spelled in the
        // receiving class's scope and the closure in the base's. A destination
        // that is the closure's own return there is that return, and a value of
        // the base's `T` converts nothing. Only the receiver is of the receiving
        // class, so a return at a class above it keeps the destination `this`
        // widens to.
        let own_return = self.mir_closure(id)?.return_ty;
        let returns_receiver = match (self.role.copied_for(), self.mir.types.get(own_return)) {
            (Some(owner), Some(Type::Class { name, .. })) => {
                self.class_extends_or_equals(owner, *name)
            }
            _ => false,
        };
        let target_return_ty = target_return_ty.map(|target| {
            let received = crate::generic_bindings::substitute_existing_type(
                self.mir,
                own_return,
                self.role.closure_inherited_type_args(),
            );
            if received == target && !returns_receiver {
                own_return
            } else {
                target
            }
        });
        // The contextual function type may spell an overlapping parameter more
        // loosely than the closure's own MIR param local (e.g. an optional
        // `target?: V` lowers to `Option<SmeltUnknown>` in the destination
        // `dyn Fn` while the closure body declares its param as bare
        // `SmeltUnknown`). Thread those target param types into closure-param
        // emission so the emitted signature matches the `dyn Fn` it is cast to;
        // the body rebinds each param back to its own local type.
        let target_param_tys: Vec<TypeId> = match self.mir.types.get(dest_ty) {
            Some(Type::Function(function)) => {
                let closure = self.mir_closure(id)?;
                function
                    .params
                    .iter()
                    .take(closure.params.len())
                    .copied()
                    .collect()
            }
            _ => Vec::new(),
        };
        let closure = self.closure_text_with_extra_params(
            id,
            &extra_param_tys,
            &target_param_tys,
            target_return_ty,
            &|index, param| {
                target_function.as_ref().is_some_and(|function| {
                    self.callback_param_is_shared_reference(function, index, param)
                })
            },
        )?;
        let RenderedClosure {
            text: closure,
            binds_captures,
            cycle_edges,
        } = closure;
        if matches!(self.mir.types.get(dest_ty), Some(Type::Function(_))) {
            let adjusted_closure = if !has_captures || binds_captures {
                closure
            } else {
                let source_closure = self.mir_closure(id)?;
                let mut cloned_captures = HashSet::new();
                let capture_prelude = source_closure
                    .captures
                    .iter()
                    .filter_map(|capture| {
                        let local = self.local_decl(capture.source_local).ok()?;
                        if matches!(self.mir.types.get(local.ty), Some(Type::Function(_)))
                            && matches!(local.kind, LocalKind::Param { .. })
                        {
                            return None;
                        }
                        if !matches!(local.kind, LocalKind::Param { .. })
                            && !self
                                .declared_locals
                                .borrow()
                                .contains(&capture.source_local)
                        {
                            return None;
                        }
                        if self
                            .local_binding(capture.source_local)
                            .ok()?
                            .shared_cell()
                            .is_some()
                        {
                            return None;
                        }
                        let name = self.local_name(capture.source_local).ok()?.into_owned();
                        cloned_captures.insert(name.clone()).then(|| {
                            if self.closure_capture_needs_shared_access(source_closure, capture)
                                || self.local_uses_shared_capture_storage(capture.source_local)
                            {
                                return format!(
                                    "let smelt_capture_{name} = smelt_capture_{name}.clone();"
                                );
                            }
                            // `self` is a Rust keyword and cannot be a `let`
                            // binding, so a captured receiver takes a binding of
                            // its own.
                            if self
                                .local_binding(capture.source_local)
                                .is_ok_and(|binding| *binding == LocalBinding::Receiver)
                            {
                                return format!("let {SELF_CAPTURE_NAME} = self.clone();");
                            }
                            // Mutability is driven purely by whether the closure
                            // body actually writes through the capture:
                            // `closure_capture_body_writes` recognizes every write
                            // shape (including callback/mut-ref forwarding), so
                            // read-only captures stay non-`mut`.
                            let mutability = if self.mutable_locals.contains(&capture.source_local)
                                || source_closure
                                    .captures
                                    .iter()
                                    .find(|candidate| {
                                        candidate.source_local == capture.source_local
                                    })
                                    .is_some_and(|candidate| {
                                        self.closure_capture_body_writes(source_closure, candidate)
                                    }) {
                                "mut "
                            } else {
                                ""
                            };
                            format!("let {mutability}{name} = {name}.clone();")
                        })
                    })
                    .collect::<Vec<_>>();
                if capture_prelude.is_empty() {
                    format!("move {closure}")
                } else {
                    format!(
                        "{{\n    {}\n    move {closure}\n}}",
                        capture_prelude.join("\n    ")
                    )
                }
            };
            let callback_text = RustExpr::loose(format!("::std::rc::Rc::new({adjusted_closure})"));
            if let Some(Type::Function(function)) = self.mir.types.get(dest_ty)
                && self.is_erased_unknown_rest_function(function)
                && !function.may_throw
            {
                let source_closure = self.mir_closure(id)?;
                let mut params = source_closure
                    .params
                    .iter()
                    .map(|param| {
                        let local_index =
                            id_index(param.0, "closure param index does not fit usize")?;
                        source_closure
                            .locals
                            .get(local_index)
                            .map(|local| local.ty)
                            .ok_or_else(|| EmitError::new("closure param has no local declaration"))
                    })
                    .collect::<Result<Vec<_>, EmitError>>()?;
                // A closure with fewer parameters than the erased-rest
                // destination was rendered with the destination's own trailing
                // parameters added (`_argN`, see `closure_value_expr`): the
                // variadic rewrite of `function (...args)` leaves the closure
                // itself none. The arguments the adapter passes follow that
                // rendered signature, rest list included.
                let mut rest = source_closure.rest;
                if params.len() < function.params.len() {
                    if rest.is_none() {
                        rest = function.rest.filter(|index| *index >= params.len());
                    }
                    params.extend(function.params.iter().skip(params.len()).copied());
                }
                let source_function = FunctionType {
                    params,
                    rest,
                    required_params: source_closure.required_params,
                    mutable_params: Vec::new(),
                    return_ty: source_closure.return_ty,
                    is_async: false,
                    may_throw: source_closure.can_throw,
                };
                // `source_function` describes the closure's own parameter list,
                // not a declared callback type the closure was rendered against
                // — `adjusted_closure` above was rendered for `dest_ty`, an
                // erased-rest callable, so its parameters are owned.
                let args = self.function_args_from_smelt_args_text(
                    &source_function,
                    ErasedCallTargetAbi::ByValueClosure,
                )?;
                let call = if source_closure.can_throw {
                    RustExpr::atom(format!(
                        "(smelt_callback)({args}).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))"
                    ))
                } else {
                    RustExpr::atom(format!("(smelt_callback)({args})"))
                };
                let unknown_ty = self.type_id(Type::Unknown)?;
                // The closure was rendered to return the destination's own
                // return type (`target_return_ty` above), so that is the type
                // the adapter erases: a body returning `any` behind a declared
                // `(...args: U[]) => V` yields a real `V` when `V` is lifted.
                // The closure's own bare absent answer, else the declared
                // one (a `void` slot answers `undefined` whatever it returns).
                let returned_absence = [source_closure.return_ty, function.return_ty]
                    .iter()
                    .find_map(|ty| self.mir.types.get(*ty).and_then(Type::bare_absence));
                let return_text = if let Some(absence) = returned_absence {
                    // A closure answering a bare absent value erased to a
                    // callable value yields its tag: `undefined` for a `void`
                    // closure, not `null`, so `!== undefined` guards on the
                    // callback result behave as in JS.
                    self.carrier_format(
                        self.carrier()?,
                        format_args!(
                            "{{ {call}; {tag} }}",
                            call = call.delimited(),
                            tag = Self::absent_tag(absence)
                        ),
                    )
                } else {
                    self.rendered_at_type(
                        &call,
                        function.return_ty,
                        unknown_ty,
                        &self.render_scope(),
                    )?
                    .into_string()
                };
                let length = self.created_length_expr(source_closure)?.into_string();
                let source_closure_is_bound = BoundTarget::of(source_closure).is_some();
                // A closure on a possible cycle is registered with the cycle
                // collector, adapter included (`cycle_capture`).
                let callback = if binds_captures && !cycle_edges.is_empty() {
                    cycle_capture::registered_erased_callback(
                        &cycle_edges,
                        &adjusted_closure,
                        &return_text,
                    )
                } else {
                    format!(
                        "{{ let smelt_callback = ::std::rc::Rc::new({adjusted_closure}); ::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {return_text}) }}"
                    )
                };
                // A length read off a bound function's target is read before the
                // callback takes the target.
                let erased_function = RustExpr::loose(if source_closure_is_bound {
                    self.carrier_format(self.carrier()?, format_args!(
                        "SmeltErasedFunction {{ length: {length}, callback: {callback}, object: None }}"
                    ))
                } else {
                    self.carrier_format(self.carrier()?, format_args!(
                        "SmeltErasedFunction {{ callback: {callback}, length: {length}, object: None }}"
                    ))
                });
                // A bare function-item-as-value wrapper carries a stable item
                // key. Building this `SmeltErasedFunction` inline would mint a
                // fresh callback `Rc` on every call, so two calls of the same
                // named function constant (e.g. `doNothing()`) would never be
                // `Rc::ptr_eq`. JavaScript returns one shared singleton instead.
                // Route the build through a per-item accessor that caches ONE
                // `SmeltErasedFunction`; every call returns clones sharing one
                // inner callback `Rc`. User arrows have no key and keep the
                // inline fresh build (each arrow expression is a distinct
                // function in JavaScript).
                if let Some(key) = source_closure.function_item_key {
                    self.context
                        .minted
                        .function_item_erased_fn_accessors
                        .borrow_mut()
                        .entry(key)
                        .or_insert_with(|| erased_function.into_string());
                    return Ok(RustExpr::chain(format!("__smelt_fn_erased_{key}()")));
                }
                return Ok(erased_function);
            }
            if binds_captures && !cycle_edges.is_empty() {
                // Only a closure stored as a shared `Rc<dyn Fn(..)>` handle can
                // be held by a heap value; one passed as a generic `F` is not
                // an `Rc` at all.
                if self
                    .rendered_type(dest_ty)?
                    .to_string()
                    .starts_with("::std::rc::Rc<dyn Fn")
                {
                    return Ok(RustExpr::atom(cycle_capture::registered_closure(
                        &cycle_edges,
                        callback_text.as_str(),
                    )));
                }
            }
            return Ok(callback_text);
        }
        Ok(RustExpr::from(closure))
    }

    /// Choose one distinct Rust binding name per captured source local.
    ///
    /// A capture normally keeps the name its source binding already has in the
    /// enclosing frame, so the nested body reads the same identifier. Two things
    /// can make that name unusable, and BOTH are ordinary consequences of
    /// nesting rather than anything library-specific:
    ///
    /// * the name is one this closure's own parameters or temporaries take
    ///   (`closure_arg_{i}`, `_smelt_tmp_{n}`), so the capture would be
    ///   shadowed; and
    /// * two DIFFERENT captured locals render under the same name. Closure
    ///   parameters are all named by position, so a closure nested three deep
    ///   captures its parent's `closure_arg_0` *and* its grandparent's
    ///   `closure_arg_0` — distinct values, one identifier. The capture prelude
    ///   dedupes by name, so the second binding was dropped and both reads
    ///   resolved to whichever value was bound first.
    ///
    /// Either case takes an alias: `smelt_captured_<name>`, and when that too is
    /// already claimed, the captured local's id is appended — a name no source
    /// identifier can reach, unique within the frame and stable across runs
    /// because MIR local ids are. A capture that already lives in an enclosing
    /// shared cell (`smelt_capture_x`) goes by the name of its cell, `x`: a
    /// parameter `x` written by a closure nested deeper has a cell of that name
    /// too. An alias names the same cell, never a second one.
    fn capture_aliases(
        &self,
        closure: &MirClosure,
        own_names: &HashSet<String>,
    ) -> Result<HashMap<LocalId, String>, EmitError> {
        // Every captured local's name is spoken for before any alias is chosen:
        // the capture prelude binds the aliases IN ORDER in the enclosing
        // scope, so an alias that reuses another capture's source name shadows
        // the very binding that later line clones from.
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        for capture in &closure.captures {
            if !seen.insert(capture.source_local) {
                continue;
            }
            let binding = self.local_binding(capture.source_local)?;
            let name = binding.shared_cell().map_or_else(
                || binding.text().into_owned(),
                |cell| cell.name().to_owned(),
            );
            sources.push((capture.source_local, name));
        }
        let mut claimed = own_names.clone();
        let mut shared_source_names = HashSet::new();
        for (_, source_name) in &sources {
            if !claimed.insert(source_name.clone()) {
                shared_source_names.insert(source_name.clone());
            }
        }
        let mut aliases = HashMap::new();
        for (source_local, source_name) in sources {
            if !own_names.contains(&source_name) && !shared_source_names.contains(&source_name) {
                continue;
            }
            let mut alias = format!("smelt_captured_{source_name}");
            while !claimed.insert(alias.clone()) {
                alias = format!("{alias}_{}", source_local.0);
            }
            aliases.insert(source_local, alias);
        }
        Ok(aliases)
    }

    /// The binding a capture takes inside the closure body.
    ///
    /// Decided once, before the body renders: the body, the capture preludes and
    /// any closure nested deeper all read it from here.
    fn capture_body_binding(
        &self,
        id: smelt_mir::ClosureId,
        closure: &MirClosure,
        capture: &smelt_mir::MirClosureCapture,
        capture_aliases: &HashMap<LocalId, String>,
    ) -> Result<LocalBinding, EmitError> {
        let source = self.local_binding(capture.source_local)?;
        let alias = capture_aliases.get(&capture.source_local);
        if let Some(cell) = source.shared_cell() {
            // Captured from an enclosing shared closure: this body reaches the
            // same cell.
            return Ok(alias.map_or_else(
                || source.clone(),
                |name| LocalBinding::SharedCapture(SharedCell::named(name, cell.upgrade)),
            ));
        }
        let name = alias.map_or_else(|| source.text(), |alias| Cow::Borrowed(alias.as_str()));
        if self.is_weak_emitter_capture(id, capture) {
            // Registered as a listener on the emitter it captures: read through
            // a weak handle (see `emitter::weak_receiver`).
            return Ok(LocalBinding::WeakEmitter {
                name: name.into_owned(),
            });
        }
        if self.is_weak_receiver_capture(id, capture) {
            // Stored on the instance it captures: read through a weak capture
            // (see `emitter::weak_receiver`).
            return Ok(LocalBinding::SharedCapture(SharedCell::named(
                &name,
                CellUpgrade::WeakReceiver,
            )));
        }
        if self.closure_capture_needs_shared_access(closure, capture)
            || self.local_uses_shared_capture_storage(capture.source_local)
        {
            // A self-recursive closure holds a `Weak` to its own cell, so it
            // upgrades before borrowing. See
            // `closure_capture_is_non_escaping_self_reference`.
            let upgrade = if self.closure_capture_is_non_escaping_self_reference(closure, capture) {
                CellUpgrade::SelfRecursive
            } else {
                CellUpgrade::Strong
            };
            return Ok(LocalBinding::SharedCapture(SharedCell::named(
                &name, upgrade,
            )));
        }
        Ok(match (alias, source) {
            (Some(alias), _) => LocalBinding::Plain(alias.clone()),
            (None, LocalBinding::Receiver) => LocalBinding::Plain(SELF_CAPTURE_NAME.to_owned()),
            (None, source) => source.clone(),
        })
    }

    /// The synthetic [`MirFunction`] a closure's body is emitted from: its own
    /// signature and blocks, with every captured local declared.
    /// `return_override` replaces its return type.
    pub(super) fn closure_function(
        mir: &Mir,
        closure: &MirClosure,
        return_override: Option<TypeId>,
    ) -> Result<MirFunction, EmitError> {
        let mut closure_locals = closure.locals.clone();
        let fallback_span = closure_locals.first().map_or(
            Span {
                file: FileId(0),
                start: 0,
                end: 0,
            },
            |local| local.span,
        );
        for capture in &closure.captures {
            for captured_local in [Some(capture.source_local), capture.target_local]
                .into_iter()
                .flatten()
            {
                let index = id_index(captured_local.0, "local index does not fit usize")?;
                if closure_locals.len() <= index {
                    closure_locals.resize(
                        index.saturating_add(1),
                        LocalDecl {
                            ty: capture.ty,
                            kind: LocalKind::Temp,
                            span: fallback_span,
                            init: smelt_mir::LocalInit::Definite,
                        },
                    );
                    if let Some(local) = closure_locals.get_mut(index) {
                        local.ty = capture.ty;
                    }
                }
            }
        }
        // A mapped return type is returned as its base.
        let closure_return_ty = mir
            .types
            .stored(return_override.unwrap_or(closure.return_ty));
        // The body of an `async function*` settles a `Result` at every step, so it
        // can always fail, whatever its own statements do.
        let async_generator = closure.is_generator
            && matches!(
                mir.types.get(closure.return_ty),
                Some(Type::Generator { is_async: true, .. })
            );
        let closure_is_async = async_generator
            || matches!(mir.types.get(closure.return_ty), Some(Type::Future(_)))
            || closure.blocks.iter().any(|block| {
                matches!(block.terminator, Some(Terminator::Await { .. }))
                    || block.statements.iter().any(|statement| {
                        matches!(
                            statement,
                            Statement::Assign {
                                value: Rvalue::Await(_),
                                ..
                            }
                        )
                    })
            });
        Ok(MirFunction {
            id: FuncId::SYNTHETIC,
            name: Symbol(u32::MAX),
            type_params: Vec::new(),
            origin: HirOrigin::Body(smelt_hir::BodyId(u32::MAX)),
            // This synthetic emitter owns the body placed inside `async
            // move`. Mark future-returning/awaiting closures async so early
            // MIR returns produce the future's `Result<T, _>` output.
            is_async: closure_is_async,
            is_generator: closure.is_generator,
            is_test: false,
            can_throw: closure.can_throw || async_generator,
            is_module_body: false,
            params: closure.params.clone(),
            rest: closure.rest,
            required_params: closure.required_params,
            length: closure.length.and_then(|length| match length {
                smelt_hir::FunctionLength::Declared(declared) => Some(declared),
                smelt_hir::FunctionLength::Bound { .. } => None,
            }),
            return_ty: closure_return_ty,
            locals: closure_locals,
            blocks: closure.blocks.clone(),
            entry: closure.entry,
            // The closure body's own source language, carried from MIR: a
            // callback that stringifies an absent value has to spell it the
            // way its own file's language does.
            language: closure.language,
        })
    }

    /// Emits ignored trailing parameters when a JS callback accepts fewer
    /// arguments than the contextual function type provides.
    ///
    /// `extra_param_tys` carries the contextual types of those surplus
    /// parameters (e.g. the `index: number` and `array: T[]` a `.map` callback
    /// ignores). Each is emitted as an annotated `_arg{i}: <ty>` binding so the
    /// closure signature is fully typed even when it is stored behind an erased
    /// `Rc`/`dyn Fn` where Rust cannot otherwise infer the ignored parameters.
    fn closure_text_with_extra_params(
        &self,
        id: smelt_mir::ClosureId,
        extra_param_tys: &[TypeId],
        target_param_tys: &[TypeId],
        return_override: Option<TypeId>,
        by_reference: &dyn Fn(usize, TypeId) -> bool,
    ) -> Result<RenderedClosure, EmitError> {
        // `&` for a parameter the contextual callback type passes by shared
        // reference, empty otherwise. Every parameter-rendering site below goes
        // through this, so the closure's signature cannot drift from the `dyn Fn`
        // it is assigned to.
        let by_ref_prefix = |index: usize, param: TypeId| -> &'static str {
            if by_reference(index, param) { "&" } else { "" }
        };
        let closure = self.mir_closure(id)?;
        self.ensure_closure_owns_callbacks(closure, false)?;
        let closure_param_names = closure
            .params
            .iter()
            .enumerate()
            .map(|(index, _)| format!("closure_arg_{index}"))
            .collect::<HashSet<_>>();
        // The body's own temporaries are numbered as the enclosing function's
        // are, and one shadows a capture of the same number.
        let targets = closure
            .captures
            .iter()
            .filter_map(|capture| capture.target_local)
            .collect::<HashSet<_>>();
        let own_temps = (0_u32..)
            .map(LocalId)
            .zip(&closure.locals)
            .filter(|(temp, local)| {
                matches!(local.kind, LocalKind::Temp) && !targets.contains(temp)
            })
            .map(|(temp, _)| format!("_smelt_tmp_{}", temp.0));
        let own_names = closure_param_names
            .iter()
            .cloned()
            .chain(own_temps)
            .collect();
        let capture_aliases = self.capture_aliases(closure, &own_names)?;
        let body = {
            let function = Self::closure_function(self.mir, closure, return_override)?;
            // The closure is emitted inline inside the enclosing function, so
            // the enclosing function's in-scope type parameters (and an
            // inherited copy's substitution, a base initializer's receiver)
            // carry into its body: see `child_for_closure`.
            let mut emitter = self.child_for_closure(&function, &closure.captures)?;
            emitter.list_body = Some(smelt_mir::BodyKey::Closure(id));
            for (index, param) in closure.params.iter().enumerate() {
                emitter
                    .bindings
                    .insert(*param, LocalBinding::ClosureArg(index));
            }
            for capture in &closure.captures {
                if let Some(target) = capture.target_local {
                    // Only a callback the enclosing function BORROWS is one
                    // here (`is_function_parameter_place`). An enclosing
                    // closure's own parameter is an owned handle
                    // (`closure_arg_N`, a `SmeltErasedFunction` for the
                    // erased-rest shape), and marking its capture borrowed made
                    // `f.length` and calls read it as a `&dyn Fn` (E0308).
                    if self.is_function_parameter_place(&Place::Local(capture.source_local))? {
                        emitter.borrowed_callback_locals.insert(target);
                    }
                    let capture_binding =
                        self.capture_body_binding(id, closure, capture, &capture_aliases)?;
                    emitter.bindings.insert(target, capture_binding);
                    emitter.mark_local_declared(target);
                }
            }
            // When the contextual `dyn Fn` spells a parameter with a different
            // (looser) type than the closure's own MIR local, emit the closure
            // parameter with the contextual type and rebind it to the local
            // type in a body prelude. This keeps the closure signature
            // assignable to the target `dyn Fn` while the body continues to see
            // its own local type. Rebinds are collected so they precede the body.
            let mut param_rebinds = String::new();
            // Rebindings that turn a by-shared-reference parameter into the owned
            // value the body needs. These are emitted OUTSIDE any `async move` /
            // generator block (see the wrapper branches below), because that is the
            // whole reason a borrowed parameter cannot simply be used as-is: such a
            // block is `'static` and cannot hold a borrow of its caller's argument.
            let mut owned_param_prelude = String::new();
            // Whether this closure's body is moved into a `'static` block — an
            // `async move` future or a generator producer. Such a body can only hold
            // OWNED values, so every by-reference parameter is copied on entry.
            let body_moves_into_static_block = function.is_async
                || closure.is_generator
                || matches!(
                    self.mir.types.get(function.return_ty),
                    Some(Type::Future(_))
                );
            // Parameter locals whose emitted binding keeps the `&` the contextual
            // `dyn Fn` owes them. The body must not borrow such a binding again
            // when it forwards the parameter into another `&T` slot.
            let mut by_reference_param_locals = Vec::new();
            let mut params = closure
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    let local = emitter.local_decl(*param)?;
                    let needs_mut = emitter.local_binding_needs_mut(*param);
                    let mutability = if needs_mut { "mut " } else { "" };
                    let name = RustExpr::path(emitter.local_name(*param)?.into_owned());
                    let local_ty_text = emitter.rendered_type(local.ty)?;
                    // Only re-type a parameter when the contextual function
                    // dropped an optional wrapper the closure's own local kept
                    // flat (source `target?: V` lowers the destination param to
                    // `Option<Inner>` while the closure body declares `target`
                    // as the bare `Inner`). Restricting to this dropped-optional
                    // case keeps the coercion a lossless `unwrap_or` and avoids
                    // re-typing params whose contextual type is a genuinely
                    // different shape (which would break the body).
                    let retype = target_param_tys.get(index).copied().filter(|target_ty| {
                        emitter.optional_target_matches_flat_local(*target_ty, local.ty)
                    });
                    // An `if let` with an early return rather than a two-arm
                    // `match`: the fall-through arm below is a block, which
                    // `clippy::single_match_else` rejects.
                    if let Some(target_ty) = retype {
                        let target_ty_text = emitter.rendered_type(target_ty)?;
                        let coerced = emitter.rendered_at_type(
                            &name,
                            target_ty,
                            local.ty,
                            &self.render_scope(),
                        )?;
                        param_rebinds.push_str(&format!(
                            "let {mutability}{name}: {local_ty_text} = {coerced};\n",
                            name = name.delimited(),
                            coerced = coerced.delimited()
                        ));
                        return Ok(format!("{name}: {target_ty_text}", name = name.delimited()));
                    }
                    let by_ref = by_ref_prefix(index, local.ty);
                    // A type that passes by value everywhere else is by reference
                    // here because a generic class stores the function
                    // (`crate::stored_callables`): the body uses the value.
                    let takes_value =
                        !by_ref.is_empty() && !emitter.param_type_is_by_shared_reference(local.ty);
                    if takes_value
                        && !needs_mut
                        && matches!(
                            emitter.mir.types.get(local.ty),
                            Some(Type::Float | Type::Int | Type::Bool)
                        )
                    {
                        return Ok(format!(
                            "&{name}: &{local_ty_text}",
                            name = name.delimited()
                        ));
                    }
                    if !by_ref.is_empty()
                        && (needs_mut || body_moves_into_static_block || takes_value)
                    {
                        // The contextual `dyn Fn` passes this parameter by shared
                        // reference, but this particular closure body cannot use a
                        // borrow. Either it needs a MUTABLE binding — it reassigns the
                        // parameter, or forwards it into a `&mut` slot
                        // (`local_binding_needs_mut`) — or its body is moved into a
                        // `'static` block that can hold no borrows at all.
                        //
                        // The signature cannot change: it has to keep matching the
                        // `dyn Fn` this closure is cast to. So the body materializes
                        // its own owned copy from the reference. A JS parameter
                        // rebind, and a mutation through an owned parameter copy, are
                        // both invisible to the caller either way (see
                        // `parameter_needs_mutable_reference_in`, which is what gives
                        // the caller-visible case its own `&mut` ABI). The copy is per
                        // CALL and only in bodies that need it, never per element.
                        owned_param_prelude.push_str(&format!(
                            "let {mutability}{name}: {local_ty_text} = {name_owned}; ",
                            name_owned = name.cloned_value().tight(),
                            name = name.tight()
                        ));
                        return Ok(format!("{name}: &{local_ty_text}", name = name.delimited()));
                    }
                    if !by_ref.is_empty() {
                        by_reference_param_locals.push(*param);
                    }
                    Ok(format!(
                        "{mutability}{name}: {by_ref}{local_ty_text}",
                        name = name.delimited()
                    ))
                })
                .collect::<Result<Vec<_>, EmitError>>()?;
            if let Some(own) = emitter.own_rest_list_prologue()? {
                owned_param_prelude.push_str(&own);
                owned_param_prelude.push(' ');
            }
            // A parameter a nested closure writes lives in a cell from entry on,
            // the same prelude a function parameter gets.
            for param in &closure.params {
                if emitter.local_uses_shared_capture_storage(*param) {
                    let name = emitter.local_name(*param)?.into_owned();
                    owned_param_prelude.push_str(&format!(
                        "let smelt_capture_{name} = ::std::rc::Rc::new(::std::cell::RefCell::new({name}.clone())); "
                    ));
                }
            }
            emitter
                .by_reference_param_locals
                .extend(by_reference_param_locals);
            for (index, extra_ty) in extra_param_tys.iter().enumerate() {
                params.push(format!(
                    "_arg{index}: {}{}",
                    by_ref_prefix(closure.params.len() + index, *extra_ty),
                    emitter.rendered_type(*extra_ty)?
                ));
            }
            let params_text = params.join(", ");
            // The two non-wrapped branches below open with `{{\n{body_text}`, so the
            // prelude is spelled with a leading space and no trailing one there; the
            // `async move`/generator branches already open with `{{ ` and take the
            // prelude as-is. An empty prelude leaves both spellings byte-identical to
            // what they emitted before the by-reference ABI existed.
            // The frame takes (or discards) its receiver when CALLED: this
            // prelude runs before any `async move` or generator producer. A
            // function item's value wrapper (`ClosureThis::Forwarded`) is not a
            // JavaScript frame -- the item IS the function -- so it forwards
            // the receiver untouched to the item, whose own frame takes it.
            // An arrow's enclosing receiver is cloned per call, so an `async
            // move` or generator body owns its copy and the closure stays `Fn`.
            if self.closure_needs_frame_this(id) {
                owned_param_prelude.push_str("let smelt_frame_this = smelt_frame_this.clone(); ");
            }
            if closure.this_binding != smelt_hir::ClosureThis::Forwarded
                && let Some(prologue) = emitter.this_frame_prologue_for(
                    closure.this_binding == smelt_hir::ClosureThis::Lexical,
                )
            {
                owned_param_prelude.push_str(prologue);
                owned_param_prelude.push(' ');
            }
            let owned_param_prelude_block = if owned_param_prelude.is_empty() {
                String::new()
            } else {
                format!(" {}", owned_param_prelude.trim_end())
            };
            let mut body_text = param_rebinds;
            emitter.emit_mutable_local_preludes(&mut body_text)?;
            let returns_future = matches!(
                emitter.mir.types.get(function.return_ty),
                Some(Type::Future(_))
            );
            let returns_generator = closure.is_generator;
            // Whether this closure needs the async wrapper is decided from MIR,
            // not from scanning the emitted text: a closure is async when its
            // declared return type is a future, or when its own body performs an
            // `await` (nested Promise-continuation closures are separate MIR
            // functions and are excluded by `closure_body_awaits`).
            let awaits_inside_body = emitter.closure_body_awaits();
            // A closure that is not `async` and only hands back a promise it
            // got (`() => later()`, a function item's value wrapper) returns
            // THAT promise, as JavaScript does: wrapping it in an async block
            // that awaits it made a second promise settling a job turn later,
            // which reordered reactions on it. A fallible body keeps the
            // wrapper, which turns its throw into a rejection.
            let forwards_future = returns_future
                && !closure.is_async
                && !awaits_inside_body
                && !closure.can_throw
                && emitter.closure_yields_future_value()?;
            let is_async_block = (returns_future || awaits_inside_body) && !forwards_future;
            emitter.settles_returns = is_async_block && !returns_generator;
            let (body_outcome, body_returns_early) =
                emitter.binding_uses.tracking_early_return(|| {
                    emitter.emit_closure_block(emitter.entry_block()?, &mut body_text)
                });
            body_outcome?;
            if returns_generator {
                // A generator function expression is still an ordinary `Fn`
                // value when invoked: calling it constructs suspended state and
                // must not consume its captures. Clone each owned capture into
                // that state, then move only those clones into genawaiter's
                // producer. Shared captures clone their `Rc<RefCell<_>>` handle
                // so identity and mutation semantics remain unchanged.
                let mut cloned_generator_captures = HashSet::new();
                let capture_lines = closure
                    .captures
                    .iter()
                    .filter_map(|capture| {
                        let binding = self
                            .capture_body_binding(id, closure, capture, &capture_aliases)
                            .ok()?;
                        let handle = binding.cell_handle();
                        cloned_generator_captures
                            .insert(handle.clone())
                            .then(|| format!("let {handle} = {handle}.clone();"))
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                // When the closure's declared MIR return type is not a
                // `Type::Generator` — a `function*` expression stored in an
                // erased slot (`unknown` field, `Rc<dyn Fn() -> SmeltUnknown>`)
                // — the constructed state machine crosses the dynamic boundary
                // at construction. Erase it through the explicit
                // `IntoSmeltUnknown` adapter so the closure's Rust return type
                // matches its erased signature; a concrete `SmeltGenerator`
                // cannot inhabit the erased slot (E0308/E0271 in generated
                // remeda `length_test` and es-toolkit `isFunction_spec`).
                // The erased construction also pins the resume-protocol type
                // parameters: an empty generator (`function* () {}`) yields
                // nothing, so without the turbofish `Y`/`N` stay uninferred
                // once `.into_smelt_unknown()` consumes the concrete type
                // (E0282 in es-toolkit's `isFunction` spec). Yield operands are
                // erased at each suspension point (see `GeneratorYield` in
                // `generator.rs`), so `SmeltUnknown` channels are exact.
                let (erase_suffix, generator_turbofish) = if matches!(
                    emitter.mir.types.get(function.return_ty),
                    Some(Type::Generator { .. })
                ) {
                    ("", "")
                } else {
                    (
                        ".into_smelt_unknown()",
                        "::<SmeltUnknown, SmeltUnknown, SmeltUnknown>",
                    )
                };
                if function.is_async {
                    format!(
                        "|{params_text}| {{ {owned_param_prelude}{capture_lines} let smelt_generator_input = ::std::rc::Rc::new(::std::cell::RefCell::new(None)); let smelt_generator_producer_input = smelt_generator_input.clone(); let smelt_generator = genawaiter::rc::Gen::new(move |smelt_co| {{ let smelt_generator_input = smelt_generator_producer_input; async move {{\n{body_text}    }} }}); let smelt_generator = ::std::rc::Rc::new(::std::cell::RefCell::new(smelt_generator)); SmeltAsyncGenerator{generator_turbofish}::new(move |smelt_value| {{ *smelt_generator_input.borrow_mut() = Some(smelt_value); let smelt_generator = smelt_generator.clone(); SmeltFuture::from_future(Box::pin(async move {{ let smelt_state = {{ let mut smelt_generator = smelt_generator.borrow_mut(); smelt_generator.async_resume().await }}; Ok::<_, {ERROR_BOX}>(match smelt_state {{ genawaiter::GeneratorState::Yielded(smelt_value) => SmeltGeneratorResult::Yielded(smelt_value), genawaiter::GeneratorState::Complete(smelt_value) => SmeltGeneratorResult::Complete(smelt_value?) }}) }})) }}){erase_suffix} }}"
                    )
                } else {
                    let resume = FunctionEmitter::sync_generator_resume_closure(closure.can_throw);
                    let [completion, body_completion, completing] = emitter.completion_cell();
                    format!(
                        "|{params_text}| {{ {owned_param_prelude}{capture_lines} let smelt_generator_input = ::std::rc::Rc::new(::std::cell::RefCell::new(None)); let smelt_generator_producer_input = smelt_generator_input.clone(); {completion}let mut smelt_generator = genawaiter::rc::Gen::new(move |smelt_co| {{ let smelt_generator_input = smelt_generator_producer_input; {body_completion}async move {{\n{body_text}    }} }}); SmeltGenerator{generator_turbofish}::new({resume}){completing}{erase_suffix} }}"
                    )
                }
            } else if is_async_block {
                let output_ty = match emitter.mir.types.get(function.return_ty) {
                    Some(Type::Future(item)) => *item,
                    _ => function.return_ty,
                };
                let output_text = emitter.rendered_type(output_ty)?;
                let return_ty = format!("Result<{output_text}, {ERROR_BOX}>");
                // The channel the block yields: an erased output carries `SmeltUnknown`,
                // a generated union its own enum, and a type parameter the
                // enclosing generic keeps (`settleAll<T>`'s `async (x) => x`)
                // its own `T`, while one it erased renders `SmeltUnknown`.
                let output_is_erased = emitter.is_erased_class_type(output_ty)
                    || match emitter.mir.types.get(output_ty) {
                        Some(Type::Unknown) => true,
                        Some(Type::Union(_) | Type::TypeParam { .. }) => {
                            output_text.as_str() == "SmeltUnknown"
                        }
                        _ => false,
                    };
                let return_value = match (closure.can_throw, output_is_erased) {
                    (true, true) => self.carrier_format(self.carrier()?, format_args!("Ok::<SmeltUnknown, {ERROR_BOX}>(smelt_async_value?.into_smelt_unknown())")),
                    (true, false) => format!("Ok::<{output_text}, {ERROR_BOX}>(smelt_async_value?)"),
                    (false, true) => self.carrier_format(self.carrier()?, format_args!("Ok::<SmeltUnknown, {ERROR_BOX}>(smelt_async_value.into_smelt_unknown())")),
                    (false, false) => format!("Ok::<{output_text}, {ERROR_BOX}>(smelt_async_value)"),
                };
                // Pin the type of the `smelt_async_value` binding for the fallible,
                // non-awaited branches. When the closure body only ever throws
                // (every path is `return Err(..)`), the block's `Ok` type cannot be
                // inferred from the body alone, so `smelt_async_value?` and the
                // following `.into_smelt_unknown()` fail with E0282. This mirrors the
                // explicit return-type annotation the synchronous fallible-closure
                // path already emits: those branches apply `?` directly to
                // `smelt_async_value`, so the block is a `Result<Ok, Box<dyn Error>>`
                // whose `Ok` type equals the erased `SmeltUnknown` or the concrete
                // `output_text` the `Ok::<..>` returns already use.
                // A fallible block's tail is `Ok::<..>(..)` and the wrapper
                // applies `?` to it, so it is pinned as that `Result` whether
                // or not the body also returns early (a branch that rejoins
                // before the closure's last `return` leaves an explicit
                // `return` in an arm and the `Ok` tail after it).
                let async_value_annotation: Option<String> =
                    if body_returns_early && !closure.can_throw {
                        // Explicit returns diverge from the inner block, so pin
                        // its otherwise-unconstrained binding for Rust inference.
                        // Reaching this branch already proves the wrapper is
                        // async; contextual function types can lose their
                        // `is_async` flag while retaining a future return.
                        Some(format!(": {output_text}"))
                    } else if closure.can_throw {
                        let ok_ty_text = if output_is_erased {
                            "SmeltUnknown"
                        } else {
                            output_text.as_str()
                        };
                        Some(format!(": Result<{ok_ty_text}, {ERROR_BOX}>"))
                    } else {
                        None
                    };
                let async_value_annotation_text = async_value_annotation.unwrap_or_default();
                let mut cloned_async_captures = HashSet::new();
                let self_keep_alive: RefCell<Vec<String>> = RefCell::new(Vec::new());
                let async_capture_lines = closure
                    .captures
                    .iter()
                    .filter_map(|capture| {
                        let local = self.local_decl(capture.source_local).ok()?;
                        if matches!(self.mir.types.get(local.ty), Some(Type::Function(_)))
                            && matches!(local.kind, LocalKind::Param { .. })
                            && !self
                                .function_parameter_requires_owned(capture.source_local)
                                .ok()?
                            // Synthetic closure parameters are owned `Rc<dyn
                            // Fn>` values even though they are absent from the
                            // enclosing function's owned-parameter analysis.
                            // Clone them per invocation before `async move` so
                            // a returned async closure remains `Fn`, not
                            // `FnOnce`.
                            && !matches!(
                                self.local_binding(capture.source_local).ok()?,
                                LocalBinding::ClosureArg(_)
                            )
                            // A shadowed source name is rewritten to an alias in
                            // the nested body, so that alias must still be bound.
                            && !capture_aliases.contains_key(&capture.source_local)
                        {
                            return None;
                        }
                        // The `async move` block owns its own handle: the `Rc` of a
                        // shared cell, or a clone of a plain binding. A plain
                        // binding that took an alias is already bound under it by
                        // the enclosing prelude.
                        let binding = self
                            .capture_body_binding(id, closure, capture, &capture_aliases)
                            .ok()?;
                        let handle = binding.cell_handle();
                        // A self-recursive async closure reaches itself through a
                        // `Weak` (it must not own its own cell). Its body is a job
                        // that resumes after an `await`, possibly after the frame
                        // that owns the cell has returned (`compose`'s
                        // `dispatch(0)` returning its promise, then `next()`
                        // calling `dispatch(i + 1)` from a later job), so each
                        // call upgrades the `Weak` while the cell is certainly
                        // alive and the running body keeps that strong handle
                        // until it settles: no cycle outlives the call.
                        let keep_alive_name = self
                            .closure_capture_is_non_escaping_self_reference(closure, capture)
                            .then(|| format!("smelt_keep_alive_{}", self_keep_alive.borrow().len()));
                        cloned_async_captures.insert(handle.clone()).then(|| match keep_alive_name {
                            Some(keep_alive) => {
                                let line = format!("let {handle} = {handle}.clone(); let {keep_alive} = {handle}.upgrade();");
                                self_keep_alive.borrow_mut().push(keep_alive);
                                line
                            }
                            None => format!("let {handle} = {handle}.clone();"),
                        })
                    })
                    .collect::<Vec<_>>();
                let keep_alive_uses = self_keep_alive
                    .borrow()
                    .iter()
                    .map(|keep_alive| format!(" let _ = &{keep_alive};"))
                    .collect::<Vec<_>>()
                    .concat();
                let async_capture_prelude = if async_capture_lines.is_empty() {
                    String::new()
                } else {
                    format!("{} ", async_capture_lines.join(" "))
                };
                // This is a genuine async-closure body, so prime it: calling the
                // closure runs its synchronous prefix at call time (JS
                // eager-async-prefix semantics; see `from_future_primed`).
                format!(
                    "|{params_text}| {{ {owned_param_prelude}{async_capture_prelude}SmeltFuture::from_future_primed(Box::pin(async move {{{keep_alive_uses}\n        let smelt_async_value{async_value_annotation_text} = {{\n{body_text}        }};\n        {return_value}\n    }}) as ::std::pin::Pin<Box<dyn ::std::future::Future<Output = {return_ty}>>>) }}"
                )
            } else if function.can_throw {
                // A fallible closure returns `Result<T, Box<dyn Error>>`. When its
                // body only ever throws (every path is `return Err(..)`), neither
                // the `Ok` type nor the error type can be inferred from the body
                // alone (E0282/E0283). Spell the return type explicitly so both
                // parameters are pinned; the `Ok::<T, _>` returns emitted for this
                // closure already use this same `T`, so the annotation is exact.
                let return_ty_text = emitter.rendered_type(function.return_ty)?;
                format!(
                    "|{params_text}| -> Result<{return_ty_text}, {ERROR_BOX}> {{{owned_param_prelude_block}\n{body_text}    }}"
                )
            } else if matches!(
                emitter.mir.types.get(function.return_ty),
                Some(Type::Function(_))
            ) {
                // A closure that RETURNS a callable says so.
                //
                // A callable is a `Rc<dyn Fn(..)>` trait object, and the value
                // the body hands back is an `Rc` of the CONCRETE closure type
                // (a `Function`-typed local is deliberately left unannotated so
                // it keeps that concrete type -- see the `annotation` choice in
                // `emitter::control_flow`). Rust unsizes one into the other only
                // at a coercion site, and a closure with no return annotation
                // has none: its return type is whatever the tail expression is,
                // so the concrete closure type escaped into the closure's own
                // type and every consumer expecting the `dyn Fn` spelling
                // reported E0271 (`expected .. to return `Rc<dyn Fn() -> f64>`,
                // but it returns `Rc<{closure}>``, radash's `useZero`/`compose`
                // shapes). Spelling the declared return type makes the return
                // the coercion site, which is what the source says the closure
                // produces.
                let return_ty_text = emitter.rendered_type(function.return_ty)?;
                format!(
                    "|{params_text}| -> {return_ty_text} {{{owned_param_prelude_block}\n{body_text}    }}"
                )
            } else {
                // Shared captures are emitted as safe `Rc<RefCell<T>>` and accessed via
                // `borrow_mut()` (see `local_shared_cell`), so the closure body contains no `unsafe`
                // operations. Emit the body directly; wrapping it in an `unsafe` block only
                // produced `unnecessary unsafe block` warnings in generated crates.
                format!("|{params_text}| {{{owned_param_prelude_block}\n{body_text}    }}")
            }
        };
        // An arrow reading its enclosing frame's `this` carries that receiver
        // in, as a clone of the frame's `smelt_frame_this` (see `this_frame`).
        let needs_frame_this = self.closure_needs_frame_this(id);
        let capture_prefix = if needs_frame_this
            || closure.escapes
            || matches!(self.mir.types.get(closure.return_ty), Some(Type::Future(_)))
            || !closure.captures.is_empty()
            || closure.captures.iter().any(|capture| {
                capture.mode == smelt_hir::CaptureMode::ByValue
                    && !self
                        .capture_is_borrowed_callback_param(capture.source_local)
                        .unwrap_or(false)
            }) {
            "move "
        } else {
            ""
        };
        if capture_prefix.is_empty() {
            return Ok(RenderedClosure {
                text: body,
                binds_captures: false,
                cycle_edges: Vec::new(),
            });
        }
        let cycle_edges = self.closure_cycle_edges(id, closure);
        let mut cloned_captures = HashSet::new();
        let mut capture_prelude = closure
            .captures
            .iter()
            .filter_map(|capture| {
                let local = self.local_decl(capture.source_local).ok()?;
                // A callback parameter the function BORROWS (`&dyn Fn`) is read
                // through that borrow and is not cloned. One the function OWNS
                // (an `Rc`, as every parameter of a closure body is) is cloned
                // like any other by-value capture: rendering the same closure
                // twice (its binding and a list operation's inlined copy) moved
                // the one `Rc` into both (E0382).
                if matches!(self.mir.types.get(local.ty), Some(Type::Function(_)))
                    && matches!(local.kind, LocalKind::Param { .. })
                    && !self
                        .function_parameter_requires_owned(capture.source_local)
                        .ok()?
                    && self
                        .capture_is_borrowed_callback_param(capture.source_local)
                        .unwrap_or(false)
                    // A shadowed source name is rewritten to an alias in the
                    // nested body, so that alias must still be bound.
                    && !capture_aliases.contains_key(&capture.source_local)
                {
                    return None;
                }
                let source_name = self.local_binding(capture.source_local).ok()?.text().into_owned();
                let name = RustExpr::from(capture_aliases
                    .get(&capture.source_local)
                    .cloned()
                    .unwrap_or_else(|| source_name.clone()));
                if let Some(source_cell) = self.local_binding(capture.source_local).ok()?.shared_cell() {
                    // The source binding already renders through shared storage
                    // (it was captured from an enclosing shared closure). The
                    // nested closure body references the same `smelt_capture_x`
                    // cell directly, so clone the `Rc` into this closure's
                    // header; otherwise `move` steals the enclosing closure's
                    // cell and later uses of it fail to borrow-check.
                    let held = &source_cell.cell;
                    let cell = capture_aliases
                        .get(&capture.source_local)
                        .map_or_else(
                            || held.clone(),
                            |alias| SharedCell::named(alias, source_cell.upgrade).cell,
                        );
                    return cloned_captures
                        .insert(cell.clone())
                        .then(|| format!("let {cell} = {held}.clone();"));
                }
                cloned_captures.insert(name.clone().into_string()).then(|| {
                    if self.is_weak_emitter_capture(id, capture) {
                        return weak_receiver::emitter_prelude_text(name.as_str(), &source_name);
                    }
                    if self.is_weak_receiver_capture(id, capture) {
                        let shared = self.closure_capture_needs_shared_access(closure, capture)
                            || self.local_uses_shared_capture_storage(capture.source_local);
                        return weak_receiver::capture_prelude_text(name.as_str(), &source_name, shared);
                    }
                    if self.closure_capture_needs_shared_access(closure, capture)
                        || self.local_uses_shared_capture_storage(capture.source_local)
                    {
                        // A self-recursive closure captures a `Weak` to its own cell
                        // rather than an `Rc`, which is what stops the cycle. The
                        // frame's own binding stays the strong owner, so the cell
                        // outlives every call made through it.
                        let self_reference =
                            self.closure_capture_is_non_escaping_self_reference(closure, capture);
                        // An alias is another name for the binding's one cell.
                        if self_reference {
                            return format!(
                                "let smelt_capture_{name} = ::std::rc::Rc::downgrade(&smelt_capture_{source_name});", name = name.as_str()
                            );
                        }
                        return format!("let smelt_capture_{name} = smelt_capture_{source_name}.clone();", name = name.as_str());
                    }
                    // `self` cannot be a `let` binding in Rust, so a captured
                    // receiver takes `SELF_CAPTURE_NAME`, as
                    // `capture_body_binding` tells the body.
                    if !capture_aliases.contains_key(&capture.source_local)
                        && self
                            .local_binding(capture.source_local)
                            .is_ok_and(|binding| *binding == LocalBinding::Receiver)
                    {
                        return format!("let {SELF_CAPTURE_NAME} = {source_name}.clone();");
                    }
                    // See the sibling capture-prelude above: mutability follows
                    // real writes only, no blanket `mut` for collection types.
                    let mutability = if self.mutable_locals.contains(&capture.source_local)
                        || self.closure_capture_body_writes(closure, capture)
                    {
                        "mut "
                    } else {
                        ""
                    };
                    format!("let {mutability}{name} = {source_name}.clone();", name = name.delimited())
                })
            })
            .collect::<Vec<_>>();
        if needs_frame_this {
            capture_prelude.push("let smelt_frame_this = smelt_frame_this.clone();".to_owned());
        }
        let text = if capture_prelude.is_empty() {
            format!("{capture_prefix}{body}")
        } else {
            format!(
                "{{\n    {}\n    {capture_prefix}{body}\n}}",
                capture_prelude.join("\n    ")
            )
        };
        Ok(RenderedClosure {
            text,
            binds_captures: true,
            cycle_edges,
        })
    }

    /// Return whether this closure's own MIR body performs an `await`.
    ///
    /// The decision is read from MIR types rather than emitted text: a closure
    /// awaits when any of its own basic blocks contains an `Await` terminator or
    /// an `Rvalue::Await` statement. Nested closures (Promise continuations,
    /// `async move` blocks) are separate `MirFunction`s referenced through
    /// `Rvalue::Closure` and are never inlined into `self.function.blocks`, so
    /// their awaits are naturally excluded.
    pub(super) fn closure_body_awaits(&self) -> bool {
        self.function.blocks.iter().any(|block| {
            let terminator_awaits = matches!(&block.terminator, Some(Terminator::Await { .. }));
            let statement_awaits = block.statements.iter().any(|statement| {
                matches!(
                    statement,
                    Statement::Assign {
                        value: Rvalue::Await(_),
                        ..
                    }
                )
            });
            terminator_awaits || statement_awaits
        })
    }

    /// Return whether the value this closure yields is itself a future.
    ///
    /// An async wrapper stores the closure body's result in `smelt_async_value`.
    /// When that value is already a future (the closure returns a `new Promise`
    /// or another future without awaiting it first) the wrapper must `.await`
    /// it before producing the resolved output. This is decided from the MIR
    /// return operand types: the closure yields a future iff every `Return`
    /// terminator carries an operand whose type is `Type::Future(_)`, or an
    /// erased one that may hold a promise.
    ///
    /// Returns `false` when the closure has no `Return` terminator so the
    /// wrapper falls back to treating the body value as already-resolved, which
    /// matches the previous text-based behaviour for those degenerate shapes.
    pub(super) fn closure_yields_future_value(&self) -> Result<bool, EmitError> {
        let mut saw_return = false;
        for block in &self.function.blocks {
            if let Some(Terminator::Return(operand)) = &block.terminator {
                saw_return = true;
                let operand_ty = self.operand_ty(operand)?;
                if !matches!(self.mir.types.get(operand_ty), Some(Type::Future(_)))
                    && !self.returns_possible_promise(operand_ty)
                {
                    return Ok(false);
                }
            }
        }
        Ok(saw_return)
    }

    /// Whether a TypeScript body that returns a value of type `ty` may return a
    /// promise its type does not mention. Python awaits only where it says so.
    pub(super) fn returns_possible_promise(&self, ty: TypeId) -> bool {
        self.function.language == smelt_hir::Language::TypeScript
            && self.mir.types.get(ty) == Some(&Type::Unknown)
    }

    /// Emits a closure block with return terminators scoped to the closure body.
    pub(super) fn emit_closure_block(
        &self,
        block: &BasicBlock,
        out: &mut String,
    ) -> Result<(), EmitError> {
        self.emit_closure_block_inner(block, out, &mut Vec::new(), None, false)
    }

    /// The value a closure body leaves with at `return operand`, and its type.
    ///
    /// In an `async` block that is the settled value: a returned promise is
    /// awaited here ([`Self::settled_return`]), on the ways that return one. A
    /// closure that forwards a promise yields the promise itself.
    fn closure_returned_value(&self, operand: &Operand) -> Result<(RustExpr, TypeId), EmitError> {
        let declared = match self.mir.types.get(self.function.return_ty) {
            Some(Type::Generator { return_ty, .. }) if self.function.is_generator => *return_ty,
            _ => self.function.return_ty,
        };
        // A predicate may return any value (`rows.filter((row) => row.ok)`): its
        // caller tests what it returned, so an absent value is a `false`.
        if matches!(self.mir.types.get(declared), Some(Type::Bool))
            && matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::Optional(..))
            )
        {
            return Ok((self.truthy_operand_expr(operand)?, declared));
        }
        let settled_ty = match self.mir.types.get(declared) {
            Some(Type::Future(item)) => *item,
            _ => declared,
        };
        if let Some((settled, from)) = self.settled_return(operand, settled_ty)? {
            let value = self.rendered_at_type(&settled, from, settled_ty, &self.render_scope())?;
            return Ok((value, settled_ty));
        }
        // Not in an `async` block, so an erased value is handed out as the
        // promise it holds, seen at the declared type.
        let operand_ty = self.operand_ty(operand)?;
        let return_ty = if matches!(self.mir.types.get(operand_ty), Some(Type::Future(_)))
            || !self.settles_returns && self.returns_possible_promise(operand_ty)
        {
            declared
        } else {
            settled_ty
        };
        Ok((self.value_at_type(operand, return_ty)?, return_ty))
    }

    /// Emits a closure body MIR `Return` as an explicit `return` statement.
    ///
    /// Used both for the direct loop-exit return and for any `Return` reached
    /// while emitting a branch nested inside a loop-shaped closure body. Inside a
    /// `loop { ... }` a value can only leave the closure through an explicit
    /// `return`; a bare tail expression would instead type the loop-body block as
    /// its value type and mismatch the required `()`.
    fn emit_closure_return_statement(
        &self,
        operand: &Operand,
        out: &mut String,
    ) -> Result<(), EmitError> {
        if self.function.return_ty == self.none_ty {
            if !matches!(
                operand,
                Operand::Const(Constant::None | Constant::Undefined)
            ) && !self.is_bare_absent(self.operand_ty(operand)?)
            {
                out.push_str(&format!(
                    "    {};\n",
                    self.operand_expr(operand)?.delimited()
                ));
            }
            if self.function.can_throw || self.function.is_async {
                self.binding_uses.record_early_return();
                out.push_str(&format!("    return Ok::<(), {ERROR_BOX}>(());\n"));
            } else {
                out.push_str("    return ();\n");
            }
            return Ok(());
        }
        let (value, return_ty) = self.closure_returned_value(operand)?;
        if self.function.can_throw || self.function.is_async {
            let return_ty_text = self.rendered_type(return_ty)?;
            self.binding_uses.record_early_return();
            out.push_str(&format!(
                "    return Ok::<{return_ty_text}, {ERROR_BOX}>({value});\n",
                value = value.delimited()
            ));
        } else {
            out.push_str(&format!("    return {value};\n", value = value.delimited()));
        }
        Ok(())
    }

    /// Returns whether the closure-body block `block_id` heads a loop: one of
    /// its successors reaches it again.
    ///
    /// The closure emitter renders control flow as a tree: each branch is
    /// emitted recursively, so a block that is a join point gets duplicated once
    /// per incoming path, and a block becomes a Rust `loop { ... }` when a path
    /// from it comes back to it.
    ///
    /// Plain reachability cannot answer that question once emission is already
    /// inside a loop. Every block in a loop body reaches every other block in
    /// that body by going around the enclosing back edge, so a nested `if` or a
    /// short-circuit (`&&` / `||`) join block inside a `for` body would look
    /// self-reaching and be wrapped in a spurious `loop`. The test therefore
    /// ignores paths that leave through an enclosing region: a successor must
    /// reach `block_id` *without* crossing any block already on the emission
    /// stack (`active`, minus `block_id` itself, which is pushed before this
    /// check runs). That is the standard back-edge test restricted to the
    /// region currently being emitted, and it is what the function-level
    /// emitter's `while_header` family already does through
    /// `block_reaches_target_avoiding`.
    ///
    /// Every successor is asked, not only a `Switch`'s then-arm: a loop whose
    /// back edge is the else-arm, a `Goto`, a call's continuation or a `match`
    /// arm is a loop all the same.
    fn closure_block_is_loop_header(
        &self,
        block_id: smelt_mir::BlockId,
        terminator: &Terminator,
        active: &[smelt_mir::BlockId],
    ) -> bool {
        let enclosing = active
            .iter()
            .copied()
            .filter(|candidate| *candidate != block_id)
            .collect::<Vec<_>>();
        terminator.successors().into_iter().any(|successor| {
            self.block_reaches_target_avoiding(
                successor,
                block_id,
                &enclosing,
                &mut BlockIdSet::default(),
            )
        })
    }

    /// Emits a closure block, structuring its loops.
    ///
    /// `active` is the emission path: the blocks being emitted around this one.
    /// [`ActivePath`] pushes `block` on entry and pops it on every exit, the
    /// early returns of the throwing `Call`/`Await` arms and `?` included, so
    /// a sibling branch never sees a block of a branch already finished.
    ///
    /// A block that heads a loop ([`Self::closure_block_is_loop_header`]) is
    /// emitted as `loop { ... }` with itself as `stop`: a path that comes back
    /// to it emits nothing and the loop continues. A path that reaches the
    /// header of an *enclosing* open loop leaves through a labelled
    /// `continue 'smelt_loop_N;`, the label written only when used. A path
    /// that reaches a block on the emission path that heads no open loop is a
    /// cycle this structuring cannot express, and is an [`EmitError`] rather
    /// than code that aborts at run time.
    ///
    /// `in_loop` is set while emitting inside such a `loop`. In that context a
    /// MIR `Return` must be lowered to an explicit `return` statement rather
    /// than a bare Rust tail expression, because a value produced as the tail
    /// of a `loop { ... }` body block would mistype the block as its value type
    /// instead of the required `()`.
    pub(super) fn emit_closure_block_inner(
        &self,
        block: &BasicBlock,
        out: &mut String,
        active: &mut Vec<smelt_mir::BlockId>,
        stop: Option<smelt_mir::BlockId>,
        in_loop: bool,
    ) -> Result<(), EmitError> {
        if Some(block.id) == stop {
            return Ok(());
        }
        if active.contains(&block.id) {
            return self.emit_closure_back_edge(block.id, out);
        }
        if self.emit_closure_exit_join_break(block.id, out)
            || self.emit_open_catch_jump(block.id, out)
        {
            return Ok(());
        }
        if self.emit_catch_region(
            block,
            RegionStart::Block,
            &control_flow::Continuation::Closure {
                active,
                stop,
                in_loop,
            },
            out,
        )? {
            return Ok(());
        }
        let Some(terminator) = &block.terminator else {
            return Err(EmitError::new("closure basic block has no terminator"));
        };
        let mut path = ActivePath::enter(active, block.id);
        if self.closure_block_is_loop_header(block.id, terminator, &path) {
            return self.emit_closure_loop(block, terminator, out, &mut path, stop, in_loop);
        }
        for statement in &block.statements {
            self.emit_statement(statement, out)?;
        }
        self.emit_closure_terminator(block, terminator, out, &mut path, stop, in_loop)
    }

    /// Emits the loop headed by `block`: `loop { <block> }`, every path that
    /// returns to `block` continuing it and every other path leaving through a
    /// `return`, a throw or a labelled `continue` of an enclosing loop.
    ///
    /// When the loop's exits rejoin (`closure_loop_exit_join`), each exit
    /// instead ends at the join with `break 'smelt_loop_N;`, and the join is
    /// emitted once after the loop in the enclosing region (`stop`,
    /// `in_loop`). Without it every exit carried its own copy of the rest of
    /// the closure, so `n` sequential `for..of` loops over generators (whose
    /// `next()` call's handler is a second exit) rendered `3^n` copies.
    fn emit_closure_loop(
        &self,
        block: &BasicBlock,
        terminator: &Terminator,
        out: &mut String,
        active: &mut Vec<smelt_mir::BlockId>,
        stop: Option<smelt_mir::BlockId>,
        in_loop: bool,
    ) -> Result<(), EmitError> {
        let mut body = String::new();
        let enclosing = active
            .iter()
            .copied()
            .filter(|candidate| *candidate != block.id)
            .collect::<Vec<_>>();
        let exit_join = self.closure_loop_exit_join(block.id, &enclosing, stop);
        self.closure_loops
            .borrow_mut()
            .push((block.id, false, exit_join, false));
        let emitted = (|| {
            for statement in &block.statements {
                self.emit_statement(statement, &mut body)?;
            }
            // Both arms of a header `Switch`, and the successor of any other
            // header, run inside the generated `loop`, so a MIR `Return` they
            // reach must become an explicit `return` (see `in_loop`).
            self.emit_closure_terminator(block, terminator, &mut body, active, Some(block.id), true)
        })();
        let (labelled, exit_join_used) = self
            .closure_loops
            .borrow_mut()
            .pop()
            .map_or((false, false), |(_, labelled, _, exit_used)| {
                (labelled || exit_used, exit_used)
            });
        emitted?;
        if labelled {
            out.push_str(&format!("    '{}: loop {{\n", closure_loop_label(block.id)));
        } else {
            out.push_str("    loop {\n");
        }
        out.push_str(&body);
        out.push_str("    }\n");
        if let Some(join) = exit_join.filter(|_| exit_join_used) {
            self.emit_closure_block_inner(self.block(join)?, out, active, stop, in_loop)?;
        }
        Ok(())
    }

    /// Writes `break 'smelt_loop_N;` when `target` is the exit join of an open
    /// closure loop (the innermost one naming it), and answers whether it did.
    fn emit_closure_exit_join_break(&self, target: smelt_mir::BlockId, out: &mut String) -> bool {
        let mut loops = self.closure_loops.borrow_mut();
        let Some(open) = loops
            .iter_mut()
            .rev()
            .find(|(_, _, exit_join, _)| *exit_join == Some(target))
        else {
            return false;
        };
        open.3 = true;
        out.push_str(&format!("    break '{};\n", closure_loop_label(open.0)));
        true
    }

    /// Emits the edge to `target`, a block already on the emission path: a
    /// labelled `continue` when `target` heads an open loop, else an error.
    fn emit_closure_back_edge(
        &self,
        target: smelt_mir::BlockId,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let mut loops = self.closure_loops.borrow_mut();
        let Some(open) = loops
            .iter_mut()
            .rev()
            .find(|(header, _, _, _)| *header == target)
        else {
            return Err(EmitError::new(format!(
                "closure body has an unstructured cycle through block {}: it re-enters a block on the emission path that heads no loop",
                target.0
            )));
        };
        open.1 = true;
        out.push_str(&format!("    continue '{};\n", closure_loop_label(target)));
        Ok(())
    }

    /// Emits `block`'s terminator, its statements already written.
    pub(super) fn emit_closure_terminator(
        &self,
        block: &BasicBlock,
        terminator: &Terminator,
        out: &mut String,
        active: &mut Vec<smelt_mir::BlockId>,
        stop: Option<smelt_mir::BlockId>,
        in_loop: bool,
    ) -> Result<(), EmitError> {
        let continuation = control_flow::Continuation::Closure {
            active: &active[..],
            stop,
            in_loop,
        };
        if self.emit_catch_region(block, RegionStart::Terminator, &continuation, out)?
            || self.emit_raising_switch(block, &continuation, out)?
        {
            return Ok(());
        }
        let switch_join = if let Terminator::Switch {
            then_block,
            else_block,
            ..
        } = terminator
        {
            self.closure_branch_join(block.id, &[*then_block, *else_block], active, stop)
        } else {
            None
        };
        match terminator {
            Terminator::Return(operand) if in_loop => {
                // A `Return` reached inside a loop-shaped closure body can only
                // leave the closure through an explicit `return`; the enclosing
                // `loop { ... }` body must stay typed `()`.
                self.emit_closure_return_statement(operand, out)?;
                Ok(())
            }
            Terminator::Return(operand) => {
                if self.function.return_ty == self.none_ty {
                    if !matches!(
                        operand,
                        Operand::Const(Constant::None | Constant::Undefined)
                    ) && !self.is_bare_absent(self.operand_ty(operand)?)
                    {
                        out.push_str(&format!(
                            "    {};\n",
                            self.operand_expr(operand)?.delimited()
                        ));
                    }
                    if self.function.can_throw {
                        out.push_str(&format!("    Ok::<(), {ERROR_BOX}>(())\n"));
                    } else {
                        out.push_str("    ()\n");
                    }
                } else {
                    let (value, return_ty) = self.closure_returned_value(operand)?;
                    if self.function.can_throw {
                        let return_ty_text = self.rendered_type(return_ty)?;
                        out.push_str(&format!(
                            "    Ok::<{return_ty_text}, {ERROR_BOX}>({value})\n",
                            value = value.delimited()
                        ));
                    } else {
                        out.push_str(&format!("    {value}\n", value = value.delimited()));
                    }
                }
                Ok(())
            }
            Terminator::Goto(target) => {
                if Some(*target) == stop {
                    Ok(())
                } else {
                    self.emit_closure_block_inner(self.block(*target)?, out, active, stop, in_loop)
                }
            }
            Terminator::Call {
                callee,
                args,
                dest,
                target,
                unwind,
            } => {
                // A `try`/`catch` around the call is a real fork of the closure
                // body and must be rendered. Ignoring `unwind` sent the call
                // through `closure_call_expr_for_dest`, whose only difference from
                // the function-level path is that it rewrites a trailing `?` into
                // `unwrap_or_else(|error| panic!(..))` — which is precisely the
                // handler being discarded. A nested `function` whose body wrapped
                // a throwing call in `try`/`catch` therefore aborted the process
                // on the first throw instead of running its `catch`.
                //
                // The shared throwing emitter is reused rather than copied so the
                // closure and function paths cannot drift; `Continuation::Closure`
                // is what routes its two continuations back into this emitter.
                if let Some(handler) = unwind {
                    return self.emit_throwing_call_terminator(
                        callee,
                        args,
                        *dest,
                        *target,
                        *handler,
                        &control_flow::Continuation::Closure {
                            active: &active[..],
                            stop,
                            in_loop,
                        },
                        out,
                    );
                }
                // The same pairing as `emit_call_terminator_statement`: a
                // typed-callback result whose sole consumer erases it is
                // re-rendered at that erase (`erased_call_assignment_expr`), so
                // binding it here too evaluated the call TWICE (es-toolkit's
                // `cond`: `iteratee(predicate)` ran twice per pair, and with the
                // argument moved at its last read the second run was E0382).
                if self.function_call_result_dead_when_erased(*dest)? {
                    self.mark_local_declared(*dest);
                } else {
                    let local = self.local_decl(*dest)?;
                    let call_text = self.closure_call_expr_for_dest(callee, args, local.ty)?;
                    self.emit_closure_binding(*dest, local.ty, &call_text, out)?;
                }
                self.emit_closure_block_inner(self.block(*target)?, out, active, stop, in_loop)
            }
            Terminator::Await {
                future,
                dest,
                target,
                unwind,
            } => {
                // Same fork as the `Call` arm above: awaiting a rejecting future
                // inside a `try` must run the `catch`, not propagate with `?`.
                if let Some(handler) = unwind {
                    return self.emit_throwing_await_terminator(
                        future,
                        *dest,
                        *target,
                        *handler,
                        &control_flow::Continuation::Closure {
                            active: &active[..],
                            stop,
                            in_loop,
                        },
                        out,
                    );
                }
                let local = self.local_decl(*dest)?;
                // `SmeltFuture<T>` and generated async function calls both
                // resolve to `Result<T, Box<dyn Error>>`. Closure CFGs already
                // return `Result`, so propagate the await error exactly as the
                // ordinary control-flow emitter does instead of assigning the
                // whole `Result` into the destination's `T` local.
                let value = self.await_operand_expr(future)?.postfix(".await?");
                self.emit_closure_binding(*dest, local.ty, &value, out)?;
                self.emit_closure_block_inner(self.block(*target)?, out, active, stop, in_loop)
            }
            Terminator::Switch {
                cond,
                then_block,
                else_block,
            } if switch_join.is_some() => {
                let Some(join) = switch_join else {
                    return Err(EmitError::new("closure branch join vanished"));
                };
                // The arms rejoin at `join`: emit each up to it, then `join`
                // once. Following each arm to the end instead re-emits the
                // whole continuation per path (exponential in sequential
                // branches). Statements follow the `if`, so an arm that returns
                // must say `return` (the loop-body rule, `in_loop`).
                self.emit_closure_if(
                    cond,
                    *then_block,
                    *else_block,
                    out,
                    active,
                    Some(join),
                    true,
                )?;
                self.emit_closure_block_inner(self.block(join)?, out, active, stop, in_loop)
            }
            Terminator::Switch {
                cond,
                then_block,
                else_block,
            } => self.emit_closure_if(cond, *then_block, *else_block, out, active, stop, in_loop),
            Terminator::Match {
                scrutinee,
                arms,
                default,
            } => self.emit_closure_match(
                block.id, scrutinee, arms, *default, out, active, stop, in_loop,
            ),
            Terminator::Throw(operand) => {
                // Same helper as the function-level throw terminator.
                out.push_str(&self.throw_terminator_text(operand)?);
                Ok(())
            }
        }
    }

    /// Emits `if cond { then } else { else }` in a closure body, each arm up to `stop`.
    fn emit_closure_if(
        &self,
        cond: &Operand,
        then_block: smelt_mir::BlockId,
        else_block: smelt_mir::BlockId,
        out: &mut String,
        active: &mut Vec<smelt_mir::BlockId>,
        stop: Option<smelt_mir::BlockId>,
        in_loop: bool,
    ) -> Result<(), EmitError> {
        let branch_declared = self.declared_scope();
        out.push_str(&format!(
            "    if {} {{\n",
            self.truthy_operand_expr(cond)?.delimited()
        ));
        self.emit_closure_block_inner(self.block(then_block)?, out, active, stop, in_loop)?;
        out.push_str("    } else {\n");
        branch_declared.reset();
        self.emit_closure_block_inner(self.block(else_block)?, out, active, stop, in_loop)?;
        out.push_str("    }\n");
        branch_declared.close();
        Ok(())
    }

    /// Binds a call or `await` result to its destination local in a closure body.
    fn emit_closure_binding(
        &self,
        dest: LocalId,
        ty: TypeId,
        value: &RustExpr,
        out: &mut String,
    ) -> Result<(), EmitError> {
        let name = self.local_name(dest)?;
        if self.flow.escapes_catch(dest) {
            out.push_str(&format!("    {name} = {};\n", value.delimited()));
            return Ok(());
        }
        out.push_str(&format!(
            "    let {name}: {} = {};\n",
            self.rendered_type(ty)?,
            value.delimited()
        ));
        self.mark_local_declared(dest);
        Ok(())
    }

    /// The block where the arms of the closure-body branch at `switch_block`
    /// (the two of an `if`, or every target of a `match`) rejoin, when the
    /// branch can be emitted as one structured `if`/`match` followed by that
    /// block: its immediate post-dominator `J` over the paths that do not
    /// throw, nor return from inside one arm
    /// ([`Self::branch_rejoin_post_dominator`]). An arm that throws or returns
    /// says so explicitly (`return`), as the statement form needs.
    ///
    /// `None` keeps the per-path emission, which is right when there is
    /// nothing to rejoin or the join lies outside the region being emitted:
    /// * no post-dominator, or it is the region's own `stop` (the region ends
    ///   there anyway) or already on the emission path;
    /// * an arm can reach `stop` or a block on the emission path (an
    ///   enclosing loop header, the branch itself) without passing `J`: that
    ///   is a loop edge or region exit the plain emission owns.
    fn closure_branch_join(
        &self,
        switch_block: smelt_mir::BlockId,
        arm_targets: &[smelt_mir::BlockId],
        active: &[smelt_mir::BlockId],
        stop: Option<smelt_mir::BlockId>,
    ) -> Option<smelt_mir::BlockId> {
        let exits = active.iter().copied().chain(stop).collect::<Vec<_>>();
        let join = self.branch_rejoin_post_dominator(switch_block, arm_targets, &exits)?;
        if Some(join) == stop || active.contains(&join) {
            return None;
        }
        for arm in arm_targets.iter().copied() {
            if arm == join {
                continue;
            }
            if exits.iter().any(|exit| {
                self.block_reaches_target_avoiding(arm, *exit, &[join], &mut BlockIdSet::default())
            }) {
                return None;
            }
        }
        Some(join)
    }

    /// Emits a MIR match inside a Rust closure body.
    ///
    /// Closure blocks can end as Rust tail expressions, unlike ordinary function
    /// blocks that usually emit explicit `return` statements. This helper keeps
    /// shared match join blocks outside the generated `match` expression and
    /// lets non-joining matches remain the closure tail expression.
    #[expect(
        clippy::too_many_arguments,
        reason = "the match operands plus the closure walker's path, stop and loop context"
    )]
    fn emit_closure_match(
        &self,
        match_block: smelt_mir::BlockId,
        scrutinee: &Operand,
        arms: &[smelt_mir::MatchArm],
        default: Option<smelt_mir::BlockId>,
        out: &mut String,
        active: &mut Vec<smelt_mir::BlockId>,
        stop: Option<smelt_mir::BlockId>,
        in_loop: bool,
    ) -> Result<(), EmitError> {
        // The arms rejoin at a block they all `Goto` directly, or else at the
        // `match` block's immediate post-dominator (an arm that calls a
        // function or branches first reaches it only transitively). Without
        // the second rule each arm re-emitted the whole continuation, so `n`
        // sequential `switch` statements rendered it `cases^n` times.
        let join = match self.match_join(arms, default)? {
            Some(join) => Some(join),
            None => self.closure_branch_join(
                match_block,
                &arms
                    .iter()
                    .map(|arm| arm.target)
                    .chain(default)
                    .collect::<Vec<_>>(),
                active,
                stop,
            ),
        };
        // With a join after the `match`, the `match` is a statement, not the
        // closure's tail: an arm that returns must say `return`, as inside a
        // loop, or its value became the arm's (mismatched) tail and control
        // fell through to the join (`switch` with no `default` whose cases
        // all return, E0308).
        let arm_in_loop = in_loop || join.is_some();
        let scrutinee_text = self.match_scrutinee_expr(scrutinee)?;
        out.push_str(&format!(
            "    match {scrutinee_text} {{\n",
            scrutinee_text = scrutinee_text.delimited()
        ));
        let match_declared = self.declared_scope();
        let scrutinee_ty = self.operand_ty(scrutinee)?;
        for arm in arms {
            out.push_str(&format!(
                "        {} => {{\n",
                self.match_label_text_for_scrutinee(&arm.label, scrutinee_ty)
            ));
            self.emit_closure_block_inner(self.block(arm.target)?, out, active, join, arm_in_loop)?;
            out.push_str("        }\n");
            match_declared.reset();
        }
        if let Some(default_block) = default {
            out.push_str("        _ => {\n");
            self.emit_closure_block_inner(
                self.block(default_block)?,
                out,
                active,
                join,
                arm_in_loop,
            )?;
            out.push_str("        }\n");
        } else {
            out.push_str("        _ => {}\n");
        }
        // Every arm ended with the set reset to the snapshot; close the scope
        // HERE so the join emitted below keeps its declarations.
        match_declared.close();
        if join.is_some() {
            out.push_str("    };\n");
        } else {
            out.push_str("    }\n");
        }
        if let Some(join_block) = join {
            self.emit_closure_block_inner(self.block(join_block)?, out, active, stop, in_loop)?;
        }
        Ok(())
    }

    /// Resolve a callback operand to the Rust closure expression that constructed it.
    pub(super) fn closure_operand_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        let Some(local) = operand.local() else {
            return Err(EmitError::new(
                "list callback must be a non-escaping closure local",
            ));
        };
        for block in &self.function.blocks {
            for statement in &block.statements {
                if let Statement::Assign {
                    dest,
                    value: Rvalue::Closure { id, .. },
                } = statement
                    && *dest == local
                {
                    return self.closure_expr(*id);
                }
            }
        }
        Err(EmitError::new(
            "list callback closure construction was not found",
        ))
    }

    /// Resolve a local to the closure local it aliases, following simple copy assignments.
    fn closure_source_local(&self, local: LocalId) -> LocalId {
        let mut current = local;
        for _ in 0_u8..8 {
            if self.local_write_count(current) > 1 {
                return current;
            }
            let mut next = None;
            for block in &self.function.blocks {
                for statement in &block.statements {
                    if let Statement::Assign {
                        dest,
                        value:
                            Rvalue::Use(
                                Operand::Copy(Place::Local(source))
                                | Operand::Move(Place::Local(source)),
                            ),
                    } = statement
                        && *dest == current
                    {
                        next = Some(*source);
                    }
                }
            }
            let Some(source) = next else {
                return current;
            };
            if source == current {
                return current;
            }
            current = source;
        }
        current
    }

    /// How many statements write `local`; a value it holds is only statically
    /// known when this is at most one.
    fn local_write_count(&self, local: LocalId) -> usize {
        self.function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter(|statement| match statement {
                Statement::Assign { dest, .. } => *dest == local,
                Statement::AssignPlace {
                    place: Place::Local(written),
                    ..
                } => *written == local,
                Statement::DictEntryUpdate { current, .. } => *current == local,
                // A projected write changes what the base holds, not which
                // value the base local is.
                Statement::AssignPlace { .. } => false,
                // A fresh per-iteration cell holds no value until the
                // declaration's own assignment writes it.
                Statement::StorageLive(_) => false,
            })
            .count()
    }

    /// Resolve a callback operand to a Rust closure shaped like its function type.
    ///
    /// JavaScript array callbacks may declare fewer formal parameters than the
    /// runtime supplies. The declared operand type records the contextual
    /// callback shape, so this path asks closure emission to add ignored
    /// trailing parameters before iterator code calls the callback with
    /// `(item, index, array)` or `(acc, item, index, array)`.
    pub(super) fn closure_operand_expr_for_declared_type(
        &self,
        operand: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let Some(local) = operand.local() else {
            return Err(EmitError::new(
                "list callback must be a non-escaping closure local",
            ));
        };
        let dest_ty = self.operand_ty(operand)?;
        let source_local = self.closure_source_local(local);
        // A local written on several paths (`cond ? a : b`) has no single
        // construction to inline: the caller renders the local's runtime value.
        if self.local_write_count(source_local) > 1 {
            return Err(EmitError::new("list callback is selected at runtime"));
        }
        self.constructed_closure(source_local).map_or_else(
            || {
                Err(EmitError::new(
                    "list callback closure construction was not found",
                ))
            },
            |id| self.closure_expr_for_type(id, dest_ty),
        )
    }

    /// The callback `operand` as a list, form or sort operation takes it: the
    /// closure it was constructed as, or the function value it holds.
    ///
    /// The operation keeps the value it is given, so one a later statement
    /// still reads (`const by = up ? asc : desc; xs.sort(by); ys.sort(by)`) is
    /// a new handle to it. A callback parameter is borrowed.
    pub(super) fn called_callback_expr(&self, operand: &Operand) -> Result<RustExpr, EmitError> {
        if let Ok(constructed) = self.closure_operand_expr_for_declared_type(operand) {
            return Ok(constructed);
        }
        let value = self.operand_expr(operand)?;
        let read_again = match operand {
            Operand::Copy(place @ Place::Local(_)) => !self.is_function_parameter_place(place)?,
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => false,
        };
        Ok(if read_again && !value.is_borrowed_callback() {
            value.cloned_value()
        } else {
            value
        })
    }

    /// The closure constructed into `local`.
    fn constructed_closure(&self, local: LocalId) -> Option<smelt_mir::ClosureId> {
        self.function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .find_map(|statement| match statement {
                Statement::Assign {
                    dest,
                    value: Rvalue::Closure { id, .. },
                } if *dest == local => Some(*id),
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            })
    }

    /// Whether calling the callback `operand` may read a list that exists
    /// outside it.
    ///
    /// It cannot when it is a closure built here that calls no other code and
    /// only computes with scalars: a list is read through an operand that holds
    /// it (`a.children.length`, `(a as unknown[]).length`), as an element
    /// (`order[a]`), or inside a value that is read whole (`${a}`), wherever
    /// the closure got it: a capture, a module binding or its own parameters.
    pub(super) fn callback_may_read_lists(&self, operand: &Operand) -> Result<bool, EmitError> {
        let constructed = operand
            .local()
            .map(|local| self.closure_source_local(local))
            .filter(|local| self.local_write_count(*local) <= 1)
            .and_then(|local| self.constructed_closure(local));
        let Some(id) = constructed else {
            return Ok(true);
        };
        let closure = self.mir_closure(id)?;
        let function = Self::closure_function(self.mir, closure, None)?;
        let body = self.child_for_closure(&function, &closure.captures)?;
        let is_scalar = |read: &Operand| -> Result<bool, EmitError> {
            Ok(match read.place() {
                None => true,
                Some(Place::Index { .. } | Place::Global { .. }) => false,
                Some(Place::Local(_) | Place::Field { .. }) => {
                    body.type_is_scalar(body.operand_ty(read)?)
                }
            })
        };
        for block in &function.blocks {
            if matches!(block.terminator, Some(Terminator::Call { .. })) {
                return Ok(true);
            }
            for statement in &block.statements {
                let (value, stored_ty) = match statement {
                    Statement::Assign { dest, value } => (value, body.local_decl(*dest)?.ty),
                    Statement::AssignPlace {
                        place: place @ (Place::Local(_) | Place::Field { .. }),
                        value,
                    } => (value, body.place_ty(place)?),
                    Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => {
                        return Ok(true);
                    }
                    Statement::StorageLive(_) => continue,
                };
                // Passing a value on at its own type reads nothing inside it.
                if let Rvalue::Use(moved) = value
                    && matches!(
                        moved.place(),
                        Some(Place::Local(_) | Place::Field { .. }) | None
                    )
                    && body.operand_ty(moved)? == stored_ty
                {
                    continue;
                }
                let mut operands = Vec::new();
                value.reads(|read| operands.push(read.clone()));
                for read in &operands {
                    if !is_scalar(read)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// Whether a value of `ty` holds no other value: a primitive, or one of
    /// several.
    fn type_is_scalar(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::Float
                | Type::BigInt
                | Type::String
                | Type::PyStr
                | Type::Symbol
                | Type::None(_)
                | Type::Never,
            ) => true,
            Some(Type::Optional(inner, _)) => self.type_is_scalar(*inner),
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.type_is_scalar(*arm)),
            _ => false,
        }
    }
}

/// The label of the closure-body `loop` headed by `header`.
fn closure_loop_label(header: smelt_mir::BlockId) -> String {
    format!("smelt_loop_{}", header.0)
}

/// The closure emitter's emission path with one block pushed for as long as
/// this guard lives.
///
/// The push and the pop are one value, so every exit of the frame that pushed
/// (a `return`, a `?`) pops: the stack cannot leak a finished block into a
/// sibling branch.
struct ActivePath<'a> {
    /// The path the block was pushed onto.
    blocks: &'a mut Vec<smelt_mir::BlockId>,
}

impl<'a> ActivePath<'a> {
    /// Pushes `block` onto `blocks` until the guard drops.
    fn enter(blocks: &'a mut Vec<smelt_mir::BlockId>, block: smelt_mir::BlockId) -> Self {
        blocks.push(block);
        Self { blocks }
    }
}

impl std::ops::Deref for ActivePath<'_> {
    type Target = Vec<smelt_mir::BlockId>;

    /// The path, this guard's block on top.
    fn deref(&self) -> &Self::Target {
        self.blocks
    }
}

impl std::ops::DerefMut for ActivePath<'_> {
    /// The path, for a nested frame to push onto.
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.blocks
    }
}

impl Drop for ActivePath<'_> {
    /// Pops the block this guard pushed.
    fn drop(&mut self) {
        self.blocks.pop();
    }
}
