//! Parameter and closure-capture ownership analysis: which parameters need mutable-reference ABI, which captured bindings must use shared (RefCell) storage, and the closure-body write detection behind those decisions.

use super::*;
use crate::rust::RustExpr;
use smelt_hir::FunctionType;

impl FunctionEmitter<'_> {
    /// Returns whether a parameter should be passed by mutable reference.
    ///
    /// JavaScript collection parameters share object identity with the caller.
    /// When a function mutates such a parameter in place, an owned Rust `Vec` or
    /// map would mutate only a local copy. Rebinding the parameter itself still
    /// stays owned because that does not update the caller's binding in JS.
    pub(super) fn parameter_needs_mutable_reference(&self, local: LocalId) -> bool {
        self.parameter_needs_mutable_reference_in(self.function, local)
    }

    /// Returns whether a parameter in `function` needs mutable-reference ABI.
    pub(super) fn parameter_needs_mutable_reference_in(
        &self,
        function: &MirFunction,
        local: LocalId,
    ) -> bool {
        self.parameter_needs_mutable_reference_in_seen(function, local, &mut Vec::new())
    }

    /// Returns whether a parameter type carries JavaScript object identity.
    ///
    /// Mutating fields or indexed entries through such a parameter must update
    /// the caller-visible value. Plain scalar parameters still remain owned
    /// Rust values because rebinding the parameter itself does not update the
    /// source caller's binding.
    pub(super) fn parameter_type_has_shared_mutation_semantics(&self, ty: TypeId) -> bool {
        // A reference-class parameter is a handle: passing it by value shares the
        // underlying cell, so mutations already reach the caller's object and the
        // `&mut` ABI is neither needed nor wanted (`&self` methods only). Delegating
        // to a reference-class field from a `&self` method therefore never demands
        // a `&mut` the caller cannot supply.
        if self.is_reference_class_type(ty) {
            return false;
        }
        self.mir.types.get(ty).is_some_and(|kind| {
            matches!(kind, Type::List(_) | Type::Set(_) | Type::Dict(_, _))
                || matches!(kind, Type::Class { .. })
        })
    }

    /// Returns whether a parameter needs mutable-reference ABI, tracking the
    /// active query stack so recursive forwarding does not loop forever.
    fn parameter_needs_mutable_reference_in_seen(
        &self,
        function: &MirFunction,
        local: LocalId,
        seen: &mut Vec<(usize, LocalId)>,
    ) -> bool {
        if !function.params.contains(&local) {
            return false;
        }
        // An async function's body is a `'static` boxed future that outlives
        // the call (`SmeltFuture`), and a generator's is a `'static` resumable
        // state machine, so neither can hold a borrow of the caller's value:
        // two pending calls over one list were two live `&mut` borrows (E0499)
        // of a local the future outlived (E0597), and a generator's `&mut`
        // parameter could not be returned inside it. Every collection
        // type that reaches here is a shared handle (`SmeltList`, `SmeltRecord`,
        // `SmeltJsMap`, the set containers, a reference class), so the owned
        // parameter is another handle on the caller's object and its writes
        // reach the caller, as in JavaScript.
        if function.is_async || function.is_generator {
            return false;
        }
        if !self
            .function_local_decl(function, local)
            .is_ok_and(|decl| self.parameter_type_has_shared_mutation_semantics(decl.ty))
        {
            return false;
        }
        // `a = [9]; a.push(1)`: the parameter names another container from there
        // on, and the caller's keeps its elements. A `&mut` can be neither
        // re-bound to the new one nor written through; a handle of its own can,
        // and its writes before the assignment still reach the caller.
        if self.parameter_is_reassigned_container(function, local) {
            return false;
        }
        let key = (std::ptr::from_ref(function).addr(), local);
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
        let needs_reference = function.blocks.iter().any(|block| {
            if block.statements.iter().any(|statement| match statement {
                // Only in-place mutation through the parameter (`param.field = …`
                // / `param[i] = …`) needs the shared `&mut` ABI so the write
                // reaches the caller's value. Rebinding the whole parameter
                // (`Place::Local`, e.g. `iteratees = iteratees[0]`) is a local
                // reassignment that JavaScript never propagates to the caller, so
                // it stays an owned `mut` binding — matching this function's
                // contract. Lumping `Place::Local` in here made owned rebinds emit
                // `&mut SmeltList<…>` and then fail to accept an owned assignment.
                // The store goes through a class handle, which any binding of it
                // reaches.
                Statement::AssignPlace {
                    value: Rvalue::StoreBack(_),
                    ..
                } => false,
                Statement::AssignPlace {
                    place:
                        Place::Field {
                            base: candidate, ..
                        }
                        | Place::Index {
                            base: candidate, ..
                        },
                    ..
                } if *candidate == local => true,
                // The stored value of any assignment can mutate the parameter
                // or forward it into a mutable callback slot, whatever the
                // target is.
                Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                    self.rvalue_mutates_local(value, local)
                        || self.rvalue_forwards_local_to_mutable_callback(function, value, local)
                }
                // A fused entry update writes through a `Dict` base, and every
                // dict representation (`SmeltRecord`, `SmeltPropKeyRecord`,
                // `SmeltJsMap`) is a shared handle: the owned parameter's
                // write already reaches the caller, and the `mut` binding the
                // entry accessor needs comes from the local mutability scan.
                // Its stored value is a `Use`/`Unary`/`Binary` over constants
                // and the entry itself, which mutates and forwards nothing.
                Statement::DictEntryUpdate { .. } => false,
                // A fresh per-iteration binding writes nothing through the
                // parameter.
                Statement::StorageLive(_) => false,
            }) {
                return true;
            }
            if let Some(Terminator::Call { callee, args, .. }) = &block.terminator {
                return match callee {
                    Callee::Static(function_id, _) => {
                        args.iter().enumerate().any(|(index, arg)| {
                            Self::operand_originates_from_local(
                                function,
                                arg,
                                local,
                                &mut Vec::new(),
                            ) && self
                                .mir
                                .functions
                                .get(usize::try_from(function_id.0).unwrap_or(usize::MAX))
                                .and_then(|called_function| {
                                    called_function.params.get(index).map(|param| {
                                        self.parameter_needs_mutable_reference_in_seen(
                                            called_function,
                                            *param,
                                            seen,
                                        )
                                    })
                                })
                                .unwrap_or(false)
                        })
                    }
                    Callee::Indirect(operand) => {
                        let callee_ty = match operand.place() {
                            Some(Place::Local(callee_local)) => self
                                .function_local_decl(function, *callee_local)
                                .ok()
                                .map(|decl| decl.ty),
                            Some(Place::Field { base, field }) => self
                                .function_local_decl(function, *base)
                                .ok()
                                .and_then(|decl| self.structural_record_fields(decl.ty))
                                .and_then(|fields| {
                                    fields
                                        .into_iter()
                                        .find(|candidate| candidate.name == *field)
                                        .map(|candidate| candidate.ty)
                                }),
                            // An element or global slot names no declared callback type.
                            Some(Place::Index { .. } | Place::Global { .. }) | None => None,
                        };
                        let function_ty = match callee_ty.and_then(|ty| self.mir.types.get(ty)) {
                            Some(Type::Function(function_ty)) => Some(function_ty),
                            _ => None,
                        };
                        function_ty.is_some_and(|callback_ty| {
                            args.iter().enumerate().any(|(index, arg)| {
                                Self::operand_originates_from_local(
                                    function,
                                    arg,
                                    local,
                                    &mut Vec::new(),
                                ) && self.param_passed_by_mut_ref(callback_ty, index)
                            })
                        })
                    }
                    Callee::Builtin(_) | Callee::Op(..) | Callee::BaseInit(_) => false,
                };
            }
            false
        });
        seen.pop();
        needs_reference
    }

    /// Whether `function`, or a closure created in it, assigns its parameter
    /// `local`, a container that is a shared handle, as a whole.
    fn parameter_is_reassigned_container(&self, function: &MirFunction, local: LocalId) -> bool {
        self.function_local_decl(function, local).is_ok_and(|decl| {
            matches!(
                self.mir.types.get(decl.ty),
                Some(Type::List(_) | Type::Set(_) | Type::Dict(_, _))
            )
        }) && self.blocks_assign_whole(&function.blocks, local)
    }

    /// Whether `blocks` assign their local `local` as a whole, directly or
    /// through a closure they create that captures it, however deeply nested.
    fn blocks_assign_whole(&self, blocks: &[BasicBlock], local: LocalId) -> bool {
        blocks.iter().any(|block| {
            block.terminator.as_ref().and_then(Terminator::defs) == Some(local)
                || block.statements.iter().any(|statement| {
                    statement.defs() == Some(local)
                        || matches!(
                            statement.value(),
                            Some(Rvalue::Closure { id, .. }) if self.closure_assigns_whole(*id, local)
                        )
                })
        })
    }

    /// Whether the closure `id` captures `source`, a local of the body creating
    /// it, and assigns it as a whole ([`Self::blocks_assign_whole`]).
    fn closure_assigns_whole(&self, id: smelt_mir::ClosureId, source: LocalId) -> bool {
        self.mir
            .closures
            .get(usize::try_from(id.0).unwrap_or(usize::MAX))
            .is_some_and(|closure| {
                closure.captures.iter().any(|capture| {
                    capture.source_local == source
                        && capture
                            .target_local
                            .is_some_and(|target| self.blocks_assign_whole(&closure.blocks, target))
                })
            })
    }

    /// Return whether an rvalue forwards a parameter into a mutable callback slot.
    fn rvalue_forwards_local_to_mutable_callback(
        &self,
        function: &MirFunction,
        value: &Rvalue,
        local: LocalId,
    ) -> bool {
        let Rvalue::ClosureCall { callee, args } = value else {
            return false;
        };
        let callee_ty = match callee.place() {
            Some(Place::Local(callee_local)) => self
                .function_local_decl(function, *callee_local)
                .ok()
                .map(|decl| decl.ty),
            Some(Place::Field { base, field }) => self
                .function_local_decl(function, *base)
                .ok()
                .and_then(|decl| self.structural_record_fields(decl.ty))
                .and_then(|fields| {
                    fields
                        .into_iter()
                        .find(|candidate| candidate.name == *field)
                        .map(|candidate| candidate.ty)
                }),
            // An element or global slot names no declared callback type.
            Some(Place::Index { .. } | Place::Global { .. }) | None => None,
        };
        let Some(Type::Function(function_ty)) = callee_ty.and_then(|ty| self.mir.types.get(ty))
        else {
            return false;
        };
        args.iter().enumerate().any(|(index, arg)| {
            self.param_passed_by_mut_ref(function_ty, index)
                && Self::operand_originates_from_local(function, arg, local, &mut Vec::new())
        })
    }

    /// Return whether an operand is the parameter itself or a temporary copy of it.
    ///
    /// MIR introduces copy temporaries before calls. Mutation-ABI analysis must
    /// follow those aliases so forwarding a shared object into a mutable
    /// callback still borrows the original caller-visible value.
    fn operand_originates_from_local(
        function: &MirFunction,
        operand: &Operand,
        origin: LocalId,
        seen: &mut Vec<LocalId>,
    ) -> bool {
        Self::operand_originates_from_local_in_blocks(&function.blocks, operand, origin, seen)
    }

    /// Like `operand_originates_from_local` but works on a raw block slice so it
    /// can also analyze closure bodies (which are not `MirFunction`s).
    fn operand_originates_from_local_in_blocks(
        blocks: &[BasicBlock],
        operand: &Operand,
        origin: LocalId,
        seen: &mut Vec<LocalId>,
    ) -> bool {
        let Some(local) = operand.local() else {
            return false;
        };
        if local == origin {
            return true;
        }
        if seen.contains(&local) {
            return false;
        }
        seen.push(local);
        let result = blocks.iter().any(|block| {
            block.statements.iter().any(|statement| {
                matches!(
                    statement,
                    Statement::Assign {
                        dest,
                        value: Rvalue::Use(source),
                    } if *dest == local
                        && Self::operand_originates_from_local_in_blocks(
                            blocks, source, origin, seen,
                        )
                )
            })
        });
        seen.pop();
        result
    }

    /// Renders an argument for a mutable-reference collection parameter.
    ///
    /// `callee_emission_scope` is the set of type parameters the callee actually
    /// emits as real Rust generics, supplied only for a *static* call where a
    /// callee `MirFunction` exists. It is needed because MIR type identity is
    /// not Rust type identity: [`smelt_hir::Symbol`] is name-interned, so a
    /// generic caller's `SmeltList<T>` local and an erased callee's declared
    /// `T[]` parameter are the SAME `TypeId` while rendering as
    /// `SmeltList<T>` and `SmeltList<SmeltUnknown>`. A `&mut` reference is
    /// invariant in its element, so passing the place straight through on
    /// TypeId equality alone is `E0308`.
    ///
    /// When the two renderings disagree the argument is rendered through
    /// [`FunctionEmitter::demoting_erased_argument_expr`], which is a
    /// *demotion signal* rather than a rendering the emitted crate keeps: it
    /// touches the erased carrier, so the generic trial
    /// (`FunctionEmitter::renders_real_generics`) rejects the caller's
    /// generic signature, and the re-render with both sides erased takes the
    /// pass-through branch again. Declining to emit generics is always sound;
    /// emitting an invariant `&mut` at the wrong element type is not.
    ///
    /// `None` means "no callee emission scope to compare against" — an indirect
    /// call through a function *value*, whose target type is rendered in the
    /// caller's own scope, so MIR identity already implies rendered identity.
    pub(super) fn mutable_reference_argument_expr(
        &self,
        operand: &Operand,
        target: TypeId,
        callee_emission_scope: Option<&HashSet<Symbol>>,
    ) -> Result<RustExpr, EmitError> {
        let text = match operand {
            Operand::Copy(place) | Operand::Move(place) => {
                if let Place::Local(local) = place
                    && self.function.id.0 != u32::MAX
                    && self.function.params.contains(local)
                    && self.parameter_needs_mutable_reference(*local)
                    && !self.links_mutable_argument(
                        self.place_ty(place)?,
                        target,
                        callee_emission_scope,
                    )
                {
                    return self.place_expr(place);
                }
                let place_ty = self.place_ty(place)?;
                // A reference-class value is a shared handle: a `&mut` to a
                // CLONE of the handle reaches the same cell, so the callee's
                // field writes land in the caller's object, while rebinding the
                // parameter stays local, as in JavaScript. Borrowing the
                // caller's binding itself needed it declared `mut` (E0596 on a
                // by-value parameter forwarded into a mutable slot).
                if place_ty == target && self.is_reference_class_type(place_ty) {
                    let handle = self.place_expr(place)?.cloned_value();
                    return Ok(RustExpr::loose(format!(
                        "&mut {handle}",
                        handle = handle.tight()
                    )));
                }
                if place_ty == target {
                    if self.argument_renders_alike_across_call(
                        place_ty,
                        target,
                        callee_emission_scope,
                    )? {
                        self.place_expr(place)?
                    } else {
                        // On this `&mut` path the token stands for a borrow no
                        // expression can bridge, so the caller must erase
                        // whole whatever MIR says about its type parameters.
                        self.context.request_trial_demotion();
                        self.demoting_erased_argument_expr(place, place_ty)?
                    }
                } else if self.list_argument_aliases_callee_parameter(
                    place_ty,
                    target,
                    callee_emission_scope,
                )? {
                    // Different `TypeId`s, one Rust type: there is nothing to
                    // convert, so borrow the caller's own list and let the
                    // callee mutate it in place.
                    self.place_expr(place)?
                } else {
                    // HAZARD (unfixed): a coercion that has to change the
                    // element representation collects into a fresh backing
                    // store, so the callee mutates a temporary and the caller's
                    // container is left untouched. The pairs that only LOOKED
                    // like a conversion are handled by the alias arm above;
                    // what reaches here is a genuine representation change
                    // (`SmeltList<f64>` into an erased-element parameter --
                    // three such call sites exist in the es-toolkit corpus).
                    // Refusing the emit aborts the whole crate, and carrying the
                    // mutation back needs the temporary-plus-write-back channel
                    // `mut_list_call::mut_list_adapter_arg` has and this
                    // single-expression seam does not, so the hazard is named
                    // here rather than papered over.
                    self.value_at_type(operand, target)?
                }
            }
            Operand::Const(_) => self.value_at_type(operand, target)?,
        };
        Ok(RustExpr::loose(format!("&mut {text}", text = text.tight())))
    }

    /// The `&mut` argument at `index` of `args`, when it must be a handle of its
    /// own on the container it names.
    ///
    /// - Another argument names the same container (`merge(list, list)`,
    ///   `merge(o.items, o.items)`): two borrows of one place cannot live
    ///   together.
    /// - The container is read through a cell, a closure's capture or a field of
    ///   a shared object: the cell's guard gives no `&mut`, and one that lives
    ///   as long as the call panics when the callee writes the same object.
    ///
    /// A container is a shared handle, so the callee writes the caller's
    /// elements through another one all the same. `None` for every other
    /// argument, which [`Self::mutable_reference_argument_expr`] renders.
    pub(super) fn container_handle_argument(
        &self,
        args: &[Operand],
        index: usize,
        target: TypeId,
        callee_emission_scope: Option<&HashSet<Symbol>>,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(place) = args.get(index).and_then(Self::named_place) else {
            return Ok(None);
        };
        let in_cell = self.place_is_in_cell(place)?;
        let mentions = args
            .iter()
            .filter(|arg| Self::named_place(arg) == Some(place))
            .count();
        let ty = self.place_ty(place)?;
        let shared = matches!(
            self.mir.types.get(ty),
            Some(Type::List(_) | Type::Set(_) | Type::Dict(_, _) | Type::JsMap(_, _))
        ) && !matches!(place, Place::Local(local) if self.local_is_vec_list(*local));
        if (mentions < 2 && !in_cell)
            || !shared
            || ty != target
            || !self.argument_renders_alike_across_call(ty, target, callee_emission_scope)?
        {
            return Ok(None);
        }
        let handle = self.place_expr(place)?.cloned_value();
        // A read that ends its own borrow is a block already.
        Ok(Some(RustExpr::loose(
            if in_cell && !self.read_is_released(place) {
                format!("&mut {{ {handle} }}", handle = handle.as_str())
            } else {
                format!("&mut {handle}", handle = handle.tight())
            },
        )))
    }

    /// Whether `place`, a local or a field, is read through a cell's guard: a
    /// binding that closures share, here or in the function around this one, or
    /// a field of a reference class.
    fn place_is_in_cell(&self, place: &Place) -> Result<bool, EmitError> {
        let root = match place {
            Place::Local(local) | Place::Field { base: local, .. } => *local,
            Place::Index { .. } | Place::Global { .. } => return Ok(false),
        };
        Ok(self.place_is_reference_class_field(place) || self.local_shared_cell(root)?.is_some())
    }

    /// The local or field `operand` names.
    fn named_place(operand: &Operand) -> Option<&Place> {
        match operand {
            Operand::Copy(place) | Operand::Move(place) => {
                matches!(place, Place::Local(_) | Place::Field { .. }).then_some(place)
            }
            Operand::Const(_) => None,
        }
    }

    /// Whether a list of type `arg_ty` reaches a `&mut` parameter of type
    /// `target` as its linked erased view (`crate::list_links`). The view is a
    /// list of its own that shares the caller's elements, so a reference this
    /// function was handed is not passed on: it has the other element type.
    fn links_mutable_argument(
        &self,
        arg_ty: TypeId,
        target: TypeId,
        callee_emission_scope: Option<&HashSet<Symbol>>,
    ) -> bool {
        // A type parameter the callee emits is bound by the argument itself.
        if callee_emission_scope.is_some_and(|scope| self.type_mentions_any(target, scope)) {
            return false;
        }
        matches!(self.mir.types.get(arg_ty), Some(Type::List(item))
            if self.links_list_to_unknown(*item, target, &self.render_scope()))
    }

    /// Whether a `&mut` list argument and the callee's list parameter are the
    /// SAME Rust type, so the argument can be borrowed rather than converted.
    ///
    /// MIR distinguishes more list types than Rust does: `unknown[]` and an
    /// erased callee's `T[]` are different `TypeId`s that both render
    /// `SmeltList<SmeltUnknown>`. Keying the element coercion on `TypeId`
    /// inequality therefore rebuilt the buffer for pairs with nothing to
    /// convert — and a rebuild allocates a fresh `Rc<RefCell<Vec<_>>>`, so the
    /// callee mutated a temporary and the caller's array never saw the write
    /// (an in-place `remove(arr, pred)` silently did nothing).
    ///
    /// Both halves have to agree for this to be an alias, and they are asked
    /// separately because they can differ: the CALLER's rendering of the two
    /// element types ([`FunctionEmitter::same_rust_repr`]) and the CALLEE's
    /// rendering of its own parameter. A callee that kept its type parameter
    /// renders `SmeltList<T>` where the caller has `SmeltList<SmeltUnknown>` —
    /// still a real conversion, and still not something a `&mut` can bridge, so
    /// it keeps the existing coercion path. With no callee scope to consult
    /// (an indirect call through a function value) this answers `false` rather
    /// than guessing.
    fn list_argument_aliases_callee_parameter(
        &self,
        arg_ty: TypeId,
        target: TypeId,
        callee_emission_scope: Option<&HashSet<Symbol>>,
    ) -> Result<bool, EmitError> {
        if !matches!(
            (self.mir.types.get(arg_ty), self.mir.types.get(target)),
            (Some(Type::List(_)), Some(Type::List(_)))
        ) {
            return Ok(false);
        }
        if !self.same_rust_repr(arg_ty, target)? {
            return Ok(false);
        }
        let Some(scope) = callee_emission_scope else {
            return Ok(false);
        };
        let caller_scope = self.current_function_type_params();
        let caller_text = self
            .rust_type(arg_ty, false, &TypeSubstitution::lexical(&caller_scope))?
            .into_string();
        let target_text = self
            .rust_type(target, false, &TypeSubstitution::callee_emission(scope))?
            .into_string();
        Ok(caller_text == target_text)
    }

    /// Return whether the caller's rendering of `arg_ty` equals the callee's
    /// rendering of `target`, so passing the place straight through is
    /// type-correct.
    ///
    /// MIR type identity is not Rust type identity: [`smelt_hir::Symbol`] is
    /// name-interned, so a generic caller's `SmeltList<T>` local and an erased
    /// callee's declared `T[]` parameter are the SAME `TypeId` while rendering
    /// as `SmeltList<T>` and `SmeltList<SmeltUnknown>`. Every pass-through that
    /// keys on `TypeId` equality has to consult this first — the `&mut` path
    /// ([`FunctionEmitter::mutable_reference_argument_expr`], where the failure
    /// is invariance) and the by-value static-call path (where the failure is a
    /// lifted caller statically calling a demoted callee whose type parameters
    /// share names).
    ///
    /// Always `true` when there is no callee emission scope to compare against.
    pub(super) fn argument_renders_alike_across_call(
        &self,
        arg_ty: TypeId,
        target: TypeId,
        callee_emission_scope: Option<&HashSet<Symbol>>,
    ) -> Result<bool, EmitError> {
        let Some(scope) = callee_emission_scope else {
            return Ok(true);
        };
        // Only a *demotable* caller may report a mismatch. The disagreement is
        // reported by rendering text the body-cleanliness trial rejects, and
        // only a generic free function has that trial; a class method carries
        // its `impl<T>` parameters unconditionally and cannot fall back, so
        // reporting there would replace a compile error with a silently
        // mutation-losing temporary. Those keep their previous answer exactly.
        if !matches!(self.function.origin, HirOrigin::Body(_)) {
            return Ok(true);
        }
        let caller_scope = self.current_function_type_params();
        if caller_scope.is_empty() {
            return Ok(true);
        }
        let caller_text = self
            .rust_type(arg_ty, false, &TypeSubstitution::lexical(&caller_scope))?
            .into_string();
        let target_text = self
            .rust_type(target, false, &TypeSubstitution::callee_emission(scope))?
            .into_string();
        Ok(caller_text == target_text)
    }

    /// Render an argument whose caller and callee renderings disagree.
    ///
    /// This exists to be *rejected*. On the `&mut` path there is no inline
    /// expression that bridges a caller's `SmeltList<T>` to a callee's
    /// `SmeltList<SmeltUnknown>` while preserving the callee's write-back
    /// (`&mut` is invariant, and the convert-in-place adapter
    /// `call::static_call_mut_list_adapter` declines on the throwing-call
    /// path). On the by-value path the erasure below *would* be the correct
    /// value, but emitting it would silently throw away the caller's generics
    /// one argument at a time; demoting the caller as a whole is the honest
    /// answer, and the same token produces it.
    ///
    /// So instead of emitting an unsound borrow, this emits the element-wise
    /// erasure of the place — a type-correct expression that *does* touch the
    /// carrier. The trial records that use, the caller demotes to full erasure,
    /// and the re-render finds both sides erased and passes the place through as before.
    /// The text below therefore never reaches the emitted crate; the guards in
    /// [`FunctionEmitter::argument_renders_alike_across_call`] are what make that
    /// true, and they must not be relaxed without replacing this mechanism.
    pub(super) fn demoting_erased_argument_expr(
        &self,
        place: &Place,
        place_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let place_expr = self.place_expr(place)?;
        if matches!(self.mir.types.get(place_ty), Some(Type::List(_))) {
            return Ok(RustExpr::atom_on(&place_expr, self.carrier_format(self.carrier()?, format_args!(
                "{place_expr}.into_iter().map(IntoSmeltUnknown::into_smelt_unknown).collect::<SmeltList<_>>()", place_expr = place_expr.cloned_value().tight()
            ))));
        }
        Ok(place_expr.postfix(self.carrier_format(
            self.carrier()?,
            format_args!(".clone().into_smelt_unknown()"),
        )))
    }

    /// Returns whether a non-escaping capture must share outer storage.
    ///
    /// JavaScript closures observe the same binding as the outer scope. The
    /// generated Rust uses shared local storage when the closure body writes
    /// through that capture or when the binding is assigned after the closure
    /// is created; read-only captures of already-initialized bindings can remain
    /// cloned.
    pub(super) fn closure_capture_needs_shared_access(
        &self,
        closure: &MirClosure,
        capture: &smelt_mir::MirClosureCapture,
    ) -> bool {
        if capture.mode == smelt_hir::CaptureMode::ByMut {
            return true;
        }
        // A method bound to its record literal captures the record's handle
        // weakly (`emitter::weak_receiver`); the record local is assigned once,
        // before the capture, and the method's writes go through the record's
        // own cell, so the binding needs no shared storage.
        if self.context.weak_receivers().bound_record_local(closure.id)
            == Some(capture.source_local)
        {
            return false;
        }
        if self.local_is_assigned_after_capture(capture.source_local)
            || self.python_local_reassigned_around_capture(capture.source_local)
        {
            return true;
        }
        if closure.escapes
            && !self
                .local_decl(capture.source_local)
                .is_ok_and(|local| matches!(self.mir.types.get(local.ty), Some(Type::Function(_))))
            && self.escaping_closure_capture_is_mutated(capture.source_local)
        {
            // A binding mutated inside an escaping closure needs a shared cell so
            // the closure (stored as an `Rc<dyn Fn>`, hence only `Fn`) can mutate
            // it through interior mutability instead of requiring `FnMut`. This
            // holds whether the binding is an outer `let` or a function parameter
            // (e.g. `after`/`before`, which decrement their captured `n`
            // parameter on each call), so parameters are not excluded here.
            return true;
        }
        if capture.mode == smelt_hir::CaptureMode::ByValue {
            return false;
        }
        self.closure_capture_body_writes(closure, capture)
    }

    /// Return whether closure creation precedes an assignment to a captured binding.
    ///
    /// This is the generated-Rust storage requirement for source such as
    /// `const recursive = factory(() => recursive())`: the callback is built
    /// before the factory result initializes `recursive`, but JavaScript reads
    /// the eventual binding value when the callback executes.
    fn local_is_assigned_after_capture(&self, local: LocalId) -> bool {
        let mut observed_capture = false;
        for block in &self.function.blocks {
            for statement in &block.statements {
                match statement {
                    Statement::Assign {
                        value: Rvalue::Closure { id, .. },
                        ..
                    } => {
                        observed_capture |= self
                            .mir
                            .closures
                            .get(usize::try_from(id.0).unwrap_or(usize::MAX))
                            .is_some_and(|closure| {
                                closure
                                    .captures
                                    .iter()
                                    .any(|capture| capture.source_local == local)
                            });
                    }
                    Statement::Assign { dest, .. } if observed_capture && *dest == local => {
                        return true;
                    }
                    Statement::AssignPlace {
                        place: Place::Local(candidate),
                        ..
                    } if observed_capture && *candidate == local => return true,
                    // Other writes rebind some other local or write into a
                    // projection, which leaves the captured binding itself in
                    // place; a fused entry update binds only its own scalar
                    // `current` temporary, which no closure captures.
                    Statement::Assign { .. }
                    | Statement::AssignPlace { .. }
                    | Statement::DictEntryUpdate { .. }
                    | Statement::StorageLive(_) => {}
                }
            }
        }
        false
    }

    /// Whether, in a Python function, `local` is assigned in a block reachable
    /// from a block that creates a closure capturing it (in particular a loop
    /// body assigning the variable before the closure is created, reached
    /// again through the back edge).
    ///
    /// A Python variable is one binding per function, and a closure reads it
    /// when called (late binding): a closure created in a loop sees the value
    /// of the last iteration, not of its own. [`Self::local_is_assigned_after_capture`]
    /// scans blocks in order and misses the write that comes back around
    /// through the loop's back edge. TypeScript's `let` is a fresh binding per
    /// iteration, which by-value capture already models, so the rule is
    /// Python's alone.
    fn python_local_reassigned_around_capture(&self, local: LocalId) -> bool {
        // Only a Python variable (a named binding or a parameter) is one
        // binding per function; a temporary is bound once per evaluation.
        if self.function.language != smelt_hir::Language::Python
            || self
                .local_decl(local)
                .is_ok_and(|decl| matches!(decl.kind, LocalKind::Temp))
        {
            return false;
        }
        let assigns = |block: &BasicBlock| {
            block.statements.iter().any(|statement| match statement {
                Statement::Assign { dest, .. } => *dest == local,
                Statement::AssignPlace {
                    place: Place::Local(candidate),
                    ..
                } => *candidate == local,
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => false,
            })
        };
        let capturing: Vec<smelt_mir::BlockId> = self
            .function
            .blocks
            .iter()
            .filter(|block| {
                block.statements.iter().any(|statement| {
                    matches!(statement, Statement::Assign { value: Rvalue::Closure { id, .. }, .. }
                        if self.mir.closures.get(usize::try_from(id.0).unwrap_or(usize::MAX)).is_some_and(|closure| {
                            closure.captures.iter().any(|capture| capture.source_local == local)
                        }))
                })
            })
            .map(|block| block.id)
            .collect();
        let block_of =
            |id: smelt_mir::BlockId| self.function.blocks.iter().find(|block| block.id == id);
        let mut seen = HashSet::new();
        let mut pending: Vec<smelt_mir::BlockId> = capturing
            .iter()
            .filter_map(|id| block_of(*id))
            .filter_map(|block| block.terminator.as_ref())
            .flat_map(Terminator::successors)
            .collect();
        while let Some(next) = pending.pop() {
            if !seen.insert(next) {
                continue;
            }
            let Some(block) = block_of(next) else {
                continue;
            };
            if assigns(block) {
                return true;
            }
            pending.extend(
                block
                    .terminator
                    .as_ref()
                    .map_or_default(Terminator::successors),
            );
        }
        false
    }

    /// Whether `capture` is a closure capturing the very binding it is assigned to,
    /// in a closure that does not escape its defining frame.
    ///
    /// This is self-recursion: `const recur = (..) => { .. recur(..) .. }`. Lowered
    /// naively it is an `Rc` cycle and leaks everything the closure captured, on
    /// every call: the frame's cell holds an `Rc` to the closure, and the closure
    /// holds an `Rc` back to the cell, so neither refcount ever reaches zero. es-
    /// toolkit's `flatten` leaked ~21 KiB per call this way, growing without bound
    /// (see `benchmarks/FINDINGS.md` finding #2).
    ///
    /// When it holds, the closure captures a `Weak` to the cell instead of an `Rc`
    /// and upgrades at each self-call. That breaks the cycle while keeping the
    /// binding reachable for the whole frame, because the frame's own
    /// `smelt_capture_x` binding is the strong owner: on frame exit the cell drops,
    /// which drops the closure, which drops its captures.
    ///
    /// Staying in the frame is the load-bearing guard. A closure that outlives its
    /// frame (it is returned, or stored somewhere that does) would find the cell
    /// already gone and its `Weak` dangling, so those keep the strong capture — and
    /// keep leaking. `escapes` covers the returned case; every other way out
    /// (pushed, stored, passed on) is ruled out by
    /// [`Self::self_reference_stays_in_frame`]. That is a narrower known gap, and a
    /// deliberate one: correctness first.
    ///
    /// KNOWN GAP: mutual recursion between two closures is not covered. Neither
    /// captures the binding it is itself assigned to, so the predicate is false for
    /// both and they keep the strong capture.
    pub(super) fn closure_capture_is_non_escaping_self_reference(
        &self,
        closure: &MirClosure,
        capture: &smelt_mir::MirClosureCapture,
    ) -> bool {
        if closure.escapes {
            return false;
        }
        if !self
            .local_decl(capture.source_local)
            .is_ok_and(|local| matches!(self.mir.types.get(local.ty), Some(Type::Function(_))))
        {
            return false;
        }
        // The binding must hold THIS closure. MIR builds a closure into a temporary
        // and then assigns that temporary to the binding
        // (`_smelt_tmp_N = Closure{..}; recursive = _smelt_tmp_N;`), so a direct
        // `dest == source_local` test misses every real case; follow the temporary.
        // Closure identity is by pointer, because both references come out of
        // `mir.closures`.
        let holders =
            crate::closure_frame::closure_holders(self.mir, &self.function.blocks, closure);
        let holds_this_closure = holders.contains(&capture.source_local)
            // One hop: the binding is assigned a local that holds the closure.
            || self.function.blocks.iter().any(|block| {
                block.statements.iter().any(|statement| {
                    let Statement::Assign {
                        dest,
                        value:
                            Rvalue::Use(
                                Operand::Copy(Place::Local(source))
                                | Operand::Move(Place::Local(source)),
                            ),
                        ..
                    } = statement
                    else {
                        return false;
                    };
                    *dest == capture.source_local && holders.contains(source)
                })
            });
        holds_this_closure && self.self_reference_stays_in_frame(closure, capture, &holders)
    }

    /// Whether the closure value of a self-recursive binding never leaves the
    /// defining frame: every read of the binding or of a local holding the
    /// closure is a call of it, a copy into another such local, or this
    /// closure's own capture; inside the closure the captured binding is only
    /// called or captured by a closure the call creates (as before this check).
    ///
    /// `escapes` alone does not say this: it marks a closure that is RETURNED.
    /// One pushed into a list, stored in a field or passed to a function can
    /// outlive the frame just as well (`fns.push(down); return fns`), and with
    /// a weak self-reference its next recursive call would find the binding's
    /// cell gone. Those keep the strong capture (`docs/design/memory.md`, W7).
    fn self_reference_stays_in_frame(
        &self,
        closure: &MirClosure,
        capture: &smelt_mir::MirClosureCapture,
        holders: &[LocalId],
    ) -> bool {
        let names = |local: LocalId| local == capture.source_local || holders.contains(&local);
        crate::closure_frame::closure_stays_in_frame(
            self.mir,
            &self.function.blocks,
            closure,
            &names,
        )
    }

    /// Return whether an outer binding needs storage shared with a closure.
    ///
    /// Mutating captures observe the same JavaScript binding as reads and
    /// assignments in their defining function, so all access must use one
    /// generated `RefCell`.
    ///
    /// Answered from the function's write index, which gathers every closure
    /// capture needing shared access in one pass; scanning every block per
    /// local made this quadratic in the body length.
    pub(super) fn local_uses_shared_capture_storage(&self, local: LocalId) -> bool {
        self.local_write_index()
            .shared_capture_locals
            .contains(&local)
    }

    /// Returns whether an escaping closure mutates a captured source binding.
    ///
    /// Escaping closures can outlive their defining stack frame and can also
    /// share a captured binding with sibling closures. If any escaping closure
    /// writes the source binding, all escaping closures that capture it must
    /// use shared storage so read-only siblings observe the updated value.
    ///
    /// Only closures CREATED in the function being emitted are asked: a
    /// capture's `source_local` is a local of the creating function, and
    /// `LocalId`s are per function. Scanning every closure of the program let a
    /// closure elsewhere that mutates its own local `1` decide that this
    /// function's local `1` needs a shared cell, so a closure nested in another
    /// closure cloned a `smelt_capture_x` its enclosing body never bound
    /// (ts-pattern's `select`, E0425).
    fn escaping_closure_capture_is_mutated(&self, source_local: LocalId) -> bool {
        let created_here = self
            .function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| {
                if let Some(Rvalue::Closure { id, .. }) = statement.value() {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect::<HashSet<_>>();
        created_here
            .iter()
            .filter_map(|id| {
                self.mir
                    .closures
                    .get(usize::try_from(id.0).unwrap_or(usize::MAX))
            })
            .any(|candidate| {
                candidate.escapes
                    && candidate.captures.iter().any(|candidate_capture| {
                        candidate_capture.source_local == source_local
                            && self.closure_capture_body_writes(candidate, candidate_capture)
                    })
            })
    }

    /// Returns whether a closure body assigns to or mutates a captured local.
    ///
    /// This is the sole gate for making a cloned collection capture `mut`, so it
    /// has to recognize *every* way a closure body can write to the capture, and it
    /// stays deliberately conservative: any path it cannot prove to be read-only
    /// counts as a write. Covered write shapes:
    ///
    /// * direct rebinds (`Statement::Assign { dest == target }`) and in-place
    ///   place assignments (`x.field = …`, `x[i] = …`, `x = …`),
    /// * mutating collection rvalues (`push`, `set`, `sort`, …) via
    ///   `rvalue_mutates_local`,
    /// * callback rvalues that borrow the capture mutably
    ///   (`rvalue_borrows_local_mutably`),
    /// * forwarding the capture into a callee parameter or callback slot that
    ///   takes a mutable reference, both through `Rvalue::ClosureCall`
    ///   statements and through `Terminator::Call` (static and indirect callees),
    /// * `Terminator::Call` whose result destination is the capture itself.
    pub(super) fn closure_capture_body_writes(
        &self,
        closure: &MirClosure,
        capture: &smelt_mir::MirClosureCapture,
    ) -> bool {
        let Some(target) = capture.target_local else {
            return false;
        };
        closure.blocks.iter().any(|block| {
            let statement_writes = block.statements.iter().any(|statement| match statement {
                Statement::Assign { dest, .. } if *dest == target => true,
                // The store goes through a class handle, which any binding of it
                // reaches.
                Statement::AssignPlace {
                    value: Rvalue::StoreBack(_),
                    ..
                } => false,
                Statement::AssignPlace {
                    place:
                        Place::Local(candidate)
                        | Place::Field {
                            base: candidate, ..
                        }
                        | Place::Index {
                            base: candidate, ..
                        },
                    ..
                } if *candidate == target => true,
                // A fused entry update writes into its base's entry and binds
                // its `current` local.
                Statement::DictEntryUpdate { base, current, .. }
                    if *base == target || *current == target =>
                {
                    true
                }
                // Whatever the target, the stored value can itself write the
                // capture.
                Statement::Assign { value, .. }
                | Statement::AssignPlace { value, .. }
                | Statement::DictEntryUpdate { value, .. } => {
                    self.rvalue_mutates_local(value, target)
                        || self.rvalue_borrows_local_mutably(value, target)
                        || self.closure_rvalue_forwards_local_to_mutable_callback(
                            closure, value, target,
                        )
                        || self.nested_closure_writes_capture(value, target)
                }
                // A fresh binding cell starts the next iteration's binding;
                // it writes no value into the capture.
                Statement::StorageLive(_) => false,
            });
            statement_writes
                || self.closure_terminator_writes_local(closure, block.terminator.as_ref(), target)
        })
    }

    /// Returns whether `value` builds a NESTED closure that re-captures
    /// `target` and writes it.
    ///
    /// A write two closure levels down (`outer(async d => { d(() => { v = 1 }) })`)
    /// is still a write through the middle closure's capture: the middle
    /// closure must hand the inner one the SAME shared cell, which it can only
    /// do if its own capture is shared. Recurses through any depth of nesting.
    fn nested_closure_writes_capture(&self, value: &Rvalue, target: LocalId) -> bool {
        let Rvalue::Closure { id, .. } = value else {
            return false;
        };
        self.mir
            .closures
            .get(usize::try_from(id.0).unwrap_or(usize::MAX))
            .is_some_and(|nested| {
                nested.captures.iter().any(|nested_capture| {
                    nested_capture.source_local == target
                        && (nested_capture.mode == smelt_hir::CaptureMode::ByMut
                            || self.closure_capture_body_writes(nested, nested_capture))
                })
            })
    }

    /// Returns whether a closure block terminator writes to `target`.
    ///
    /// Mirrors the mutable-reference analysis used for function parameters but
    /// operates on a closure's own blocks and local table. A terminator writes
    /// the capture when it stores its call result into it, forwards it into a
    /// static callee parameter that needs a mutable reference, or forwards it
    /// into an indirect callback slot declared mutable.
    fn closure_terminator_writes_local(
        &self,
        closure: &MirClosure,
        terminator: Option<&Terminator>,
        target: LocalId,
    ) -> bool {
        let Some(Terminator::Call {
            callee, args, dest, ..
        }) = terminator
        else {
            return false;
        };
        if *dest == target {
            return true;
        }
        match callee {
            Callee::Static(function_id, _) => args.iter().enumerate().any(|(index, arg)| {
                Self::operand_originates_from_local_in_blocks(
                    &closure.blocks,
                    arg,
                    target,
                    &mut Vec::new(),
                ) && self
                    .mir
                    .functions
                    .get(usize::try_from(function_id.0).unwrap_or(usize::MAX))
                    .and_then(|called_function| {
                        called_function.params.get(index).map(|param| {
                            self.parameter_needs_mutable_reference_in(called_function, *param)
                        })
                    })
                    .unwrap_or(false)
            }),
            Callee::Indirect(operand) => {
                let Some(function_ty) = self
                    .closure_operand_function_type(closure, operand)
                    .filter(|ty| !ty.mutable_params.is_empty())
                else {
                    return false;
                };
                args.iter().enumerate().any(|(index, arg)| {
                    self.param_passed_by_mut_ref(function_ty, index)
                        && Self::operand_originates_from_local_in_blocks(
                            &closure.blocks,
                            arg,
                            target,
                            &mut Vec::new(),
                        )
                })
            }
            Callee::Builtin(_) | Callee::Op(..) | Callee::BaseInit(_) => false,
        }
    }

    /// Returns whether a closure-body `ClosureCall` forwards `target` into a
    /// mutable callback parameter slot.
    fn closure_rvalue_forwards_local_to_mutable_callback(
        &self,
        closure: &MirClosure,
        value: &Rvalue,
        target: LocalId,
    ) -> bool {
        let Rvalue::ClosureCall { callee, args } = value else {
            return false;
        };
        let Some(function_ty) = self
            .closure_operand_function_type(closure, callee)
            .filter(|ty| !ty.mutable_params.is_empty())
        else {
            return false;
        };
        args.iter().enumerate().any(|(index, arg)| {
            self.param_passed_by_mut_ref(function_ty, index)
                && Self::operand_originates_from_local_in_blocks(
                    &closure.blocks,
                    arg,
                    target,
                    &mut Vec::new(),
                )
        })
    }

    /// Resolves the `FunctionType` of a callee operand within a closure body.
    ///
    /// Looks the operand up in the closure's own local table (closure locals are
    /// scoped to the closure, not to `self.function`), following either a plain
    /// local or a structural record field.
    fn closure_operand_function_type(
        &self,
        closure: &MirClosure,
        operand: &Operand,
    ) -> Option<&FunctionType> {
        let callee_ty = match operand.place() {
            Some(Place::Local(callee_local)) => closure
                .locals
                .get(id_index(callee_local.0, "closure local index does not fit usize").ok()?)
                .map(|decl| decl.ty),
            Some(Place::Field { base, field }) => closure
                .locals
                .get(id_index(base.0, "closure local index does not fit usize").ok()?)
                .and_then(|decl| self.structural_record_fields(decl.ty))
                .and_then(|fields| {
                    fields
                        .into_iter()
                        .find(|candidate| candidate.name == *field)
                        .map(|candidate| candidate.ty)
                }),
            // An element or global slot names no declared callback type.
            Some(Place::Index { .. } | Place::Global { .. }) | None => None,
        }?;
        match self.mir.types.get(callee_ty) {
            Some(Type::Function(function_ty)) => Some(function_ty),
            _ => None,
        }
    }
}

/// Whether parameter `local` of `function` is emitted `&mut`, for callers outside
/// a function emitter. A function no emitter can be built for answers `false`.
pub(crate) fn parameter_is_mutable_reference(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    local: LocalId,
) -> bool {
    FunctionEmitter::new(mir, context, function)
        .is_ok_and(|emitter| emitter.parameter_needs_mutable_reference_in(function, local))
}
