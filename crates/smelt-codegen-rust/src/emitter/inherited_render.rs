//! Rendering an inherited method's copy on a subclass, and a base initializer's
//! copy: the class-parameter substitution and the receiver upcast they need.

use super::*;
use crate::rust::RustExpr;

impl<'mir> FunctionEmitter<'mir> {
    /// An emitter for `function` re-emitted as an INHERITED copy into the
    /// subclass `owner`'s `impl` block (see [`emit_role::EmitRole::InheritedCopy`]).
    ///
    /// `function` is the type-substituted clone
    /// (`crate::classes::substituted_inherited_member`); the same substitution
    /// is recorded for the closures the copy emits.
    pub(crate) fn inherited_copy(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        owner: Symbol,
    ) -> Result<Self, EmitError> {
        let mut emitter = Self::new(mir, context, function)?;
        let substitution = emitter.inherited_substitution(owner);
        emitter.role = emit_role::EmitRole::InheritedCopy {
            owner,
            substitution,
            generics: emit_role::OwnGenerics::Declared,
        };
        Ok(emitter)
    }

    /// [`Self::inherited_copy`] emitted as the method a `super` call reaches,
    /// named by `classes::super_copy_name`.
    pub(crate) fn super_copy(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        owner: Symbol,
        name: String,
    ) -> Result<Self, EmitError> {
        let mut emitter = Self::inherited_copy(mir, context, function, owner)?;
        emitter.method_name = Some(name);
        Ok(emitter)
    }

    /// An emitter for an ancestor CONSTRUCTOR rendered as the base initializer
    /// copy that runs inside `owner`'s `impl` (see `crate::base_init` and
    /// [`emit_role::EmitRole::BaseInitializerCopy`]).
    pub(crate) fn base_initializer_copy(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        function: &'mir MirFunction,
        owner: Symbol,
    ) -> Result<Self, EmitError> {
        let mut emitter = Self::new(mir, context, function)?;
        let substitution = emitter.inherited_substitution(owner);
        emitter.role = emit_role::EmitRole::BaseInitializerCopy {
            substitution,
            receiver: emit_role::BaseInitializerReceiver {
                owner,
                // The constructor's instance is local 0
                // (`HirOrigin::ClassConstructor` lowering allocates it there);
                // in the copy it is the receiver.
                receivers: HashSet::from([LocalId(0)]),
            },
        };
        Ok(emitter)
    }

    /// The substitution an inherited or base-initializer copy of this
    /// emitter's function into `owner`'s `impl` applies (see
    /// [`emit_role::InheritedSubstitution`]).
    ///
    /// Closures get the whole map. The copy's own emitter also renders closure
    /// DECLARATIONS (a callback's header, its slot type), which are spelled in
    /// the base's scope, so it applies the map too, but only to names `owner`
    /// does not declare: the copy's substituted locals spell `owner`'s own
    /// parameters, and a name both classes declare (`Middle<T> extends
    /// Base<T[]>`) must keep meaning `owner`'s there.
    pub(super) fn inherited_substitution(&self, owner: Symbol) -> emit_role::InheritedSubstitution {
        let substitutions =
            crate::classes::inherited_member_substitution(self.mir, self.function, owner);
        let owner_params: HashSet<Symbol> = crate::classes::find_class(self.mir, owner)
            .map_or_default(|class| class.type_params.iter().map(|param| param.name).collect());
        emit_role::InheritedSubstitution {
            own: substitutions
                .iter()
                .filter(|(name, _)| !owner_params.contains(name))
                .map(|(name, ty)| (*name, *ty))
                .collect(),
            closures: substitutions,
        }
    }

    /// Upcast the base-initializer receiver where its DECLARING base type is
    /// asked for, e.g. `onError = (h): Base => { ..; return this }` stored by
    /// the base constructor.
    ///
    /// In the copy the receiver's Rust value is `Self` (the derived class)
    /// while MIR still types it at the declaring base, and the flattened
    /// structs are distinct Rust types with no subtyping between them. A closure of
    /// any copied body holds the same receiver (`filter`'s in `off = () => {
    /// this.list = this.list.filter(..) }` runs after `this` is read). The
    /// value is rebuilt at the base type through the same member-wise
    /// structural adapter a base-typed value handed to a derived-typed slot
    /// already uses (Hono's `basePath`): a reference class's callable members
    /// are shared `Rc`s capturing the original instance, so calls through the
    /// upcast value still reach it. `None` when `operand` is not the receiver
    /// or the target is the owner class itself.
    pub(super) fn base_initializer_receiver_upcast_expr(
        &self,
        operand: &Operand,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let captured = if let emit_role::EmitRole::Closure(closure) = &self.role {
            closure.copied_receiver.as_ref()
        } else {
            None
        };
        let Some(receiver) = captured.or_else(|| self.role.base_initializer()) else {
            return Ok(None);
        };
        let owner = receiver.owner;
        let Some(local) = operand.local() else {
            return Ok(None);
        };
        if !receiver.receivers.contains(&local) {
            return Ok(None);
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(target) else {
            return Ok(None);
        };
        if *name == owner {
            return Ok(None);
        }
        let Some(owner_ty) = crate::base_init::constructed_class_ty(self.mir, owner)? else {
            return Ok(None);
        };
        // The base is spelled at its own parameters, which are what the owner
        // extends it at.
        let inherited = crate::generic_bindings::substitute_existing_type(
            self.mir,
            target,
            self.role.inherited_type_args(),
        );
        let value_text = self.operand_expr(operand)?;
        self.record_step(owner_ty, inherited, scope)?
            .map(|step| self.write_record_step(step, &value_text, (owner_ty, inherited), scope))
            .transpose()
    }

    /// The derived class's type, when `method` called with `args` answers the
    /// instance a base initializer copy sets up: `this.set(key, value)`, where
    /// `set` is the derived class's copy of a method that returns `this`.
    pub(super) fn initialized_instance_answered(
        &self,
        method: &MirFunction,
        args: &[Operand],
    ) -> Result<Option<TypeId>, EmitError> {
        let (Some(receiver), Some(instance)) = (
            self.role.base_initializer(),
            args.first().and_then(Operand::local),
        ) else {
            return Ok(None);
        };
        if !receiver.receivers.contains(&instance)
            || !crate::classes::inherited_copy_answers_its_class(self.mir, method, receiver.owner)
        {
            return Ok(None);
        }
        crate::base_init::constructed_class_ty(self.mir, receiver.owner)
    }

    /// Whether this emitter renders a base initializer copy.
    pub(super) const fn is_base_initializer_copy(&self) -> bool {
        self.role.base_initializer().is_some()
    }

    /// Whether `local` is the constructor instance of a base initializer copy,
    /// i.e. the receiver the copy was handed.
    ///
    /// Its Rust type is `Self` (the impl's class), never the declaring base's
    /// name, which is a different struct under flattening.
    pub(super) fn is_base_initializer_receiver(&self, local: LocalId) -> bool {
        self.role
            .base_initializer()
            .is_some_and(|receiver| receiver.receivers.contains(&local))
    }

    /// Which inherited-copy substitution applies right now; see
    /// [`InheritedScope`].
    fn inherited_scope(&self) -> InheritedScope<'_> {
        if self.inherited_bound_suspended.get() {
            return InheritedScope::Suspended;
        }
        let map = self.role.inherited_type_args();
        if map.is_empty() {
            InheritedScope::None
        } else {
            InheritedScope::Active(map)
        }
    }

    /// The receiving-scope argument of a declaring base's type parameter inside
    /// an inherited copy, unless such a bound is being rendered already.
    pub(super) fn inherited_bound(&self, name: Symbol) -> Option<TypeId> {
        match self.inherited_scope() {
            InheritedScope::Active(map) => map.get(&name).copied(),
            InheritedScope::None | InheritedScope::Suspended => None,
        }
    }

    /// Run `render` on an inherited bound with the inherited map suspended
    /// (see [`InheritedScope::Suspended`]); the previous state is restored
    /// when the guard drops, whichever way `render` returns.
    pub(super) fn with_inherited_bound<R>(&self, render: impl FnOnce() -> R) -> R {
        let _suspended = InheritedBoundSuspension::enter(self);
        render()
    }
}

/// Whether an inherited copy's base-to-receiver type substitution applies to
/// the type being rendered.
///
/// An inherited or base-initializer copy (or a closure inside one) maps the
/// declaring base's type parameters to their arguments in the receiving
/// class's scope (`emit_role::EmitRole::inherited_type_args`). The bound such a
/// parameter maps to is itself spelled in the RECEIVING class's scope, whose
/// parameter may share a declaring parameter's name (`C<T> extends B<T[]>`),
/// so while a bound is rendered the map is suspended — applying it inside
/// would recurse forever.
pub(super) enum InheritedScope<'a> {
    /// The emitter applies no substitution.
    None,
    /// The substitution applies.
    Active(&'a HashMap<Symbol, TypeId>),
    /// A bound from the substitution is being rendered; it does not apply.
    Suspended,
}

/// Holds [`InheritedScope::Suspended`] for as long as it lives.
pub(super) struct InheritedBoundSuspension<'e, 'm> {
    /// The emitter whose substitution is suspended.
    emitter: &'e FunctionEmitter<'m>,
    /// The suspension state to restore on drop.
    previous: bool,
}

impl<'e, 'm> InheritedBoundSuspension<'e, 'm> {
    /// Suspend `emitter`'s inherited substitution.
    pub(super) fn enter(emitter: &'e FunctionEmitter<'m>) -> Self {
        let previous = emitter.inherited_bound_suspended.replace(true);
        Self { emitter, previous }
    }
}

impl Drop for InheritedBoundSuspension<'_, '_> {
    /// Restore the previous suspension state.
    fn drop(&mut self) {
        self.emitter.inherited_bound_suspended.set(self.previous);
    }
}

/// How a class's `impl` block renders one instance body.
pub(crate) enum ClassBodyRole {
    /// The class's own method.
    Own,
    /// An ancestor constructor, as an initializer over `Self`. See `base_init`
    /// for why the base body must run on the derived instance rather than on a
    /// separately constructed base.
    BaseInitializer,
    /// A base method the class does not override. Smelt flattens inheritance
    /// and Rust has no method inheritance, so a base method is otherwise not
    /// callable on a subclass receiver; its polymorphic-`this` return type
    /// belongs to the impl, not to the class that declared it.
    Inherited,
    /// A method under a name of its own, beside the override that has its name.
    Super(String),
}

/// One instance body a class's `impl` block emits, besides its constructor.
pub(crate) struct ClassBody<'mir> {
    /// The body, with a base's type parameters replaced by what the class
    /// extends the base at.
    pub(crate) function: std::borrow::Cow<'mir, MirFunction>,
    /// How it is rendered.
    pub(crate) role: ClassBodyRole,
}

/// The instance bodies `class`'s `impl` block emits, in emission order.
pub(crate) fn class_bodies<'mir>(
    mir: &'mir Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Vec<ClassBody<'mir>>, EmitError> {
    let mut bodies = Vec::new();
    let mut push = |id: FuncId, role_of: &dyn Fn(&MirFunction) -> Option<ClassBodyRole>| {
        if let Some(declared) = mir.function(id)
            && let Some(role) = role_of(declared)
        {
            let function = crate::classes::substituted_inherited_member(mir, declared, class.name)
                .map_or(
                    std::borrow::Cow::Borrowed(declared),
                    std::borrow::Cow::Owned,
                );
            bodies.push(ClassBody { function, role });
        }
    };
    for constructor in crate::base_init::base_initializer_chain(mir, class)? {
        push(constructor, &|_| Some(ClassBodyRole::BaseInitializer));
    }
    for method in crate::classes::effective_class_methods(mir, class) {
        push(method, &|function| {
            Some(match function.origin {
                HirOrigin::ClassMethod { class: owner, .. } if owner == class.name => {
                    ClassBodyRole::Own
                }
                HirOrigin::ClassMethod { .. }
                | HirOrigin::ClassStaticMethod { .. }
                | HirOrigin::ClassConstructor { .. }
                | HirOrigin::Body(_) => ClassBodyRole::Inherited,
            })
        });
    }
    // The ancestor methods a `super` call reaches: this class's methods of
    // those names override them. A call in an ancestor counts too, since that
    // ancestor's methods are copied here.
    let reached = context
        .super_calls(mir)
        .iter()
        .filter(|(owner, _)| crate::classes::is_self_or_ancestor(mir, *owner, class.name))
        .map(|(_, method)| *method);
    // The class's own bodies its prototype object names where a subclass
    // overrides them, unless a `super` call already copied the same body here.
    let named = crate::class_proto::prototype_own_copies(mir, context, class)?;
    let mut copied = Vec::new();
    for method in reached.chain(named) {
        if copied.contains(&method) {
            continue;
        }
        copied.push(method);
        push(method, &|function| {
            crate::classes::super_copy_name(context, function).map(ClassBodyRole::Super)
        });
    }
    Ok(bodies)
}

impl<'mir> FunctionEmitter<'mir> {
    /// The class `local` is an instance of when it is the receiver of a body
    /// copied into a subclass: the subclass, where its type names the base.
    pub(super) fn copied_receiver_class(&self, local: LocalId) -> Option<Symbol> {
        if let Some(copy) = self.role.inherited_impl_owner() {
            return self.is_method_receiver(local).then_some(copy);
        }
        // The copy a frontend makes of a base's method for the `super` calls of
        // `class` (Python) is a method of `class`; its receiver keeps the base's
        // type.
        if let HirOrigin::ClassMethod { class, .. } = self.function.origin
            && self.is_method_receiver(local)
            && let Ok(receiver) = self.local_decl(local)
            && let Some(Type::Class { name, .. }) = self.mir.types.get(receiver.ty)
            && *name != class
        {
            return Some(class);
        }
        let captured = if let emit_role::EmitRole::Closure(scope) = &self.role {
            scope.copied_receiver.as_ref()
        } else {
            None
        };
        captured
            .or_else(|| self.role.base_initializer())
            .filter(|receiver| receiver.receivers.contains(&local))
            .map(|receiver| receiver.owner)
    }

    /// The class the source names for `receiver`, the receiver of a call. In a
    /// body copied into a subclass, `this` is an instance of the subclass, but
    /// `this.m()` still calls the method the instance has: only a body written
    /// in the class that overrides `m` reaches the ancestor's with `super`.
    pub(super) fn written_receiver_class(
        &self,
        receiver: &Operand,
    ) -> Result<Option<Symbol>, EmitError> {
        let written = receiver
            .local()
            .filter(|local| self.is_method_receiver(*local))
            .and_then(|local| {
                let body = self.mir.function(self.function.id)?;
                crate::classify::declared_local_type(&body.locals, local)
            });
        let ty = match written {
            Some(ty) => ty,
            None => self.operand_ty(receiver)?,
        };
        Ok(match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        })
    }

    /// The receiver of this copied body as a closure with `captures` holds it.
    pub(super) fn captured_copied_receiver(
        &self,
        captures: &[smelt_mir::MirClosureCapture],
    ) -> Option<emit_role::BaseInitializerReceiver> {
        let mut held = captures.iter().filter_map(|capture| {
            let owner = self.copied_receiver_class(capture.source_local)?;
            Some((owner, capture.target_local?))
        });
        let (owner, first) = held.next()?;
        Some(emit_role::BaseInitializerReceiver {
            owner,
            receivers: std::iter::once(first)
                .chain(held.map(|(_, local)| local))
                .collect(),
        })
    }

    /// The method a call of `function` on `receiver` enters in the emitted
    /// crate: in a body copied into a subclass, `this.m()` is the subclass's.
    pub(super) fn entered_method<'f>(
        &'f self,
        function: &'f MirFunction,
        receiver: &Operand,
    ) -> &'f MirFunction {
        let (HirOrigin::ClassMethod { method, .. }, Operand::Copy(place) | Operand::Move(place)) =
            (&function.origin, receiver)
        else {
            return function;
        };
        let Place::Local(local) = place else {
            return function;
        };
        self.copied_receiver_class(*local)
            .and_then(|class| {
                crate::class_polymorphism::implementing_method(self.mir, class, *method)
            })
            .and_then(|id| self.function_by_id(id))
            .unwrap_or(function)
    }

    /// What a call of `function` on `args` answers in a body copied into a
    /// subclass, where the subclass's own method declares another type than the
    /// one the body was written against (`clone(): Square` for the `Shape` that
    /// `twin()` of the base expects). `None` where the declared type holds.
    pub(super) fn copied_call_answer(
        &self,
        function: &MirFunction,
        args: &[Operand],
    ) -> Result<Option<TypeId>, EmitError> {
        let Some((entered, class)) = self.entered_override(function, args)? else {
            return Ok(None);
        };
        let answered = crate::classes::copied_return_type(self.mir, entered, class);
        let expected =
            crate::classes::copied_member_type(self.mir, function, class, function.return_ty);
        Ok(
            (answered != expected && !self.type_mentions_any(answered, &own_type_params(entered)))
                .then_some(answered),
        )
    }

    /// Give `rendered`, the arguments of a call of `function` on `args` after its
    /// receiver, the types the method entered takes them at: in a body copied into
    /// a subclass, the subclass's own method may accept more
    /// (`label(value: int | str)` for the base's `label(value: int)`).
    pub(super) fn widen_copied_call_arguments(
        &self,
        function: &MirFunction,
        args: &[Operand],
        rendered: &mut Vec<RustExpr>,
    ) -> Result<(), EmitError> {
        let Some((entered, class)) = self.entered_override(function, args)? else {
            return Ok(());
        };
        let own_params = own_type_params(entered);
        let collected = entered
            .rest
            .filter(|_| function.rest.is_none())
            .and_then(|rest| rest.checked_sub(1));
        if collected.is_some() {
            // What the call gives, without the defaults of what it omits.
            rendered.truncate(args.len().saturating_sub(1));
        }
        for (index, param) in entered.params.iter().skip(1).enumerate() {
            let taken = crate::classes::copied_member_type(
                self.mir,
                entered,
                class,
                self.function_local_decl(entered, *param)?.ty,
            );
            if collected == Some(index) {
                let tail = rendered.split_off(index.min(rendered.len()));
                let list = self.collected_tail(function, class, (index, tail), taken)?;
                rendered.push(list);
                break;
            }
            let Some(argument) = rendered.get_mut(index) else {
                rendered.push(self.missing_argument_value(taken)?);
                continue;
            };
            let Some(declared) = function.params.get(index.saturating_add(1)) else {
                continue;
            };
            let given = crate::classes::copied_member_type(
                self.mir,
                function,
                class,
                self.function_local_decl(function, *declared)?.ty,
            );
            // A callback and a list the method changes are lent, not given.
            let is_lent = matches!(self.mir.types.get(given), Some(Type::Function(_)))
                || self.parameter_needs_mutable_reference_in(entered, *param);
            if taken != given && !is_lent && !self.type_mentions_any(taken, &own_params) {
                *argument = self.rendered_at_type(argument, given, taken, &self.render_scope())?;
            }
        }
        Ok(())
    }

    /// `tail`, the arguments of a call of `function` from the one at `first` on,
    /// as the list of type `list` that a method of `class` collects them in.
    fn collected_tail(
        &self,
        function: &MirFunction,
        class: Symbol,
        (first, tail): (usize, Vec<RustExpr>),
        list: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let item = crate::record_identity::element_type(self.mir, list)
            .ok_or_else(|| EmitError::new("a rest parameter is not a list"))?;
        let scope = self.render_scope();
        let mut items = Vec::new();
        for (argument, declared) in tail
            .iter()
            .zip(function.params.iter().skip(first.saturating_add(1)))
        {
            let given = crate::classes::copied_member_type(
                self.mir,
                function,
                class,
                self.function_local_decl(function, *declared)?.ty,
            );
            items.push(self.rendered_at_type(argument, given, item, &scope)?);
        }
        Ok(RustExpr::atom(format!(
            "SmeltList::from(vec![{}])",
            items.join(", ")
        )))
    }

    /// The method a call of `function` on `args` enters in a body copied into a
    /// subclass, and that subclass.
    fn entered_override<'f>(
        &'f self,
        function: &'f MirFunction,
        args: &[Operand],
    ) -> Result<Option<(&'f MirFunction, Symbol)>, EmitError> {
        let (Some(receiver), HirOrigin::ClassMethod { method, .. }) =
            (args.first(), &function.origin)
        else {
            return Ok(None);
        };
        let Some(class) = receiver
            .local()
            .and_then(|local| self.copied_receiver_class(local))
        else {
            return Ok(None);
        };
        let is_super_call = self
            .written_receiver_class(receiver)?
            .is_some_and(|written| self.context.is_super_call(self.mir, written, function.id));
        // A method kept in a field is called through it, at the field's type.
        let is_slot = self
            .method_field(self.operand_ty(receiver)?, *method)
            .is_some();
        Ok((!is_super_call && !is_slot).then(|| (self.entered_method(function, receiver), class)))
    }

    /// An emitter for `body`, one of the instance bodies of the class `owner`.
    pub(crate) fn for_class_body(
        mir: &'mir Mir,
        context: &'mir EmitContext,
        body: &'mir ClassBody<'_>,
        owner: Symbol,
    ) -> Result<Self, EmitError> {
        let function = &*body.function;
        match &body.role {
            ClassBodyRole::Own => Self::new(mir, context, function),
            ClassBodyRole::BaseInitializer => {
                Self::base_initializer_copy(mir, context, function, owner)
            }
            ClassBodyRole::Inherited => Self::inherited_copy(mir, context, function, owner),
            ClassBodyRole::Super(name) => {
                Self::super_copy(mir, context, function, owner, name.clone())
            }
        }
    }
}

/// The type parameters `function` itself declares.
fn own_type_params(function: &MirFunction) -> HashSet<Symbol> {
    function
        .type_params
        .iter()
        .map(|param| param.name)
        .collect()
}
