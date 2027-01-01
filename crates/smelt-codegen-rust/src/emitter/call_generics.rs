//! Generic instantiation at a call site: which callee type parameters a call
//! binds, whether it monomorphizes, and the types its arguments render at.

use super::static_call_args::StaticArgumentKind;
use super::*;
use crate::destination_instances::{DestinedCall, KeptInstance, instance_at_destination};
use crate::generic_bindings::{
    CalleeTypeParamBindings, TypeParamBinding, bind_class_type_params, collect_bindings_from_types,
    substituted_type_id, substitution_matches, type_param_occurs,
};
use crate::rust::RustExpr;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{TypeArgumentValue, TypeInterner};

impl FunctionEmitter<'_> {
    /// Return the generic type parameters declared by the class that owns
    /// `function`, when `function` is a class method or constructor.
    ///
    /// Methods and constructors of a generic class are emitted inside an
    /// `impl<T> Class<T>` block, so their signatures reference the class type
    /// parameters `T` directly. Callers use this to detect arguments whose
    /// target parameter is one of those class-level type parameters.
    pub(super) fn callee_class_type_params(&self, function: &MirFunction) -> HashSet<Symbol> {
        self.callee_class_type_param_names(function)
            .into_iter()
            .collect()
    }

    /// The render scope for a value coerced to one of `function`'s **declared**
    /// parameter types.
    ///
    /// A callee parameter is the far side of a seam, so a type parameter may be
    /// spelled as a Rust identifier there only where BOTH sides spell it: the
    /// caller's item must declare the name (or the body cannot write it) and the
    /// callee must have emitted it as a real Rust generic (or its slot is
    /// `SmeltUnknown`). [`RenderScope::narrowed_to`] takes exactly that
    /// intersection.
    ///
    /// The callee's own emission scope is the class type parameters it is
    /// emitted inside plus the free-function type parameters the crate-wide gate
    /// let it keep — [`Self::callee_class_type_params`] and
    /// [`Self::callee_free_function_type_params`], each of which already returns
    /// the empty set for a callee that erases.
    ///
    /// Without this, the caller's lexical scope leaked across the seam: an
    /// argument of the demoted `find_middleware(middleware: SmeltRecord<String,
    /// SmeltList<SmeltUnknown>>, ..)` was rendered `SmeltRecord<String,
    /// SmeltList<T>>` because `RegExpRouter<T>::add` happens to declare a `T`
    /// (8 `E0308`s in the Hono router slice).
    pub(super) fn callee_parameter_render_scope(&self, function: &MirFunction) -> RenderScope {
        self.render_scope()
            .narrowed_to(&self.callee_emitted_type_params(function))
    }

    /// The type parameters `function`'s own Rust signature spells.
    pub(super) fn callee_emitted_type_params(&self, function: &MirFunction) -> HashSet<Symbol> {
        let mut emitted = self.callee_class_type_params(function);
        emitted.extend(self.callee_free_function_type_params(function));
        emitted
    }

    /// Return the generic type parameters declared by a generic free function.
    ///
    /// A generic free function (`function identity<T>(x: T): T`) is emitted as
    /// `fn identity<T: ..>(x: T) -> T`, so its parameter and return positions
    /// reference `T` directly. Callers use this to detect arguments whose target
    /// parameter is one of the callee's own type parameters, which must be
    /// passed through concretely so Rust monomorphizes the call.
    pub(super) fn callee_free_function_type_params(
        &self,
        function: &MirFunction,
    ) -> HashSet<Symbol> {
        // Only functions the crate decided to emit as real generics participate
        // in argument pass-through. Using the crate-wide decision (rather than
        // the signature-only predicate) keeps the call site in agreement with
        // the emitted definition: a function whose body forced a fall back to
        // erasure has erased (`SmeltUnknown`) parameters, so its arguments must
        // be erased here too, not passed through concretely.
        // A method declaring its own type parameters (`map<U>`) participates
        // exactly like a free function once the crate admitted it.
        if !crate::generic_lifting::may_declare_own_generics(self.mir, function)
            || matches!(function.origin, HirOrigin::ClassConstructor { .. })
            || !self.context.is_generic_function(function.id)
        {
            return HashSet::new();
        }
        function
            .type_params
            .iter()
            .map(|param| param.name)
            .collect()
    }

    /// Return the generic type parameters declared by the class that owns
    /// `function`, in declaration order.
    ///
    /// [`Self::callee_class_type_params`] answers the membership question and
    /// returns a set; binding needs the order, because the receiver type's class
    /// arguments correspond to the declaration positionally.
    fn callee_class_type_param_names(&self, function: &MirFunction) -> Vec<Symbol> {
        let class_name = match function.origin {
            HirOrigin::ClassConstructor { class, .. } | HirOrigin::ClassMethod { class, .. } => {
                class
            }
            // Static methods are emitted as receiver-free associated functions and
            // do not participate in the receiver's generic instantiation, so they
            // carry no class type parameters relevant to argument pass-through here.
            HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => return Vec::new(),
        };
        crate::classes::find_class(self.mir, class_name)
            .map_or_default(|class| class.type_params.iter().map(|param| param.name).collect())
    }

    /// How a method argument crosses to a parameter that spells the callee
    /// class's type parameters, on a receiver that fixes them.
    ///
    /// The receiver's Rust type is `Node<Arg>`, so the method's `T` IS `Arg`,
    /// and an argument of any other type is `E0308`: `set(value: T)` on a
    /// `Box<number | string>` takes the union, whatever the argument's own type
    /// is, and `set(x: V | null)` on a `Box<string>` takes an
    /// `Option<JsString>`. The receiver is read as an instance of the class
    /// that DECLARES the method ([`Self::declaring_class_instantiation`]), so
    /// an inherited copy on `Sub extends Box<number | string>` has the same
    /// answer.
    ///
    /// A bare parameter the receiver holds erased takes the erased value (a
    /// type parameter the caller cannot spell renders so in the receiver's
    /// own local). `None`, which keeps the existing pass-through, when the
    /// parameter spells no class parameter, when the receiver is not an
    /// instance of the class, when a bare parameter is bound to one the caller
    /// spells (Rust already unifies the two), and when the receiver does not
    /// fix every class parameter inside a larger type.
    fn receiver_bound_class_param_kind(
        &self,
        function: &MirFunction,
        receiver: &Operand,
        (source_ty, target_ty): (TypeId, TypeId),
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Option<StaticArgumentKind>, EmitError> {
        let HirOrigin::ClassMethod { class, .. } = function.origin else {
            return Ok(None);
        };
        let ordered = self.callee_class_type_param_names(function);
        if !ordered
            .iter()
            .any(|name| type_param_occurs(self.mir, target_ty, *name))
        {
            return Ok(None);
        }
        let Some(instance) =
            self.declaring_class_instantiation(function, self.operand_ty(receiver)?)
        else {
            return Ok(None);
        };
        let bare = match self.mir.types.get(target_ty) {
            Some(Type::TypeParam { name }) => ordered.iter().position(|param| param == name),
            _ => None,
        };
        let Some(position) = bare else {
            let bindings = bind_class_type_params(self.mir, &ordered, instance, self);
            // The class's own union is one generic enum, at the receiver's
            // arguments; the argument is one already or enters an arm of it.
            let holds_union = self.is_generic_union(peel_optional(&self.mir.types, target_ty).0)
                || self.returns_generic_union(target_ty);
            if holds_union
                && bindings.all_concrete()
                && let Some(kind) = self.class_union_kind(target_ty, source_ty, &bindings)
            {
                return Ok(Some(kind));
            }
            let stated = if bindings.all_concrete() {
                Some(bindings)
            } else {
                self.at_the_callers_generics(&ordered, instance, bindings)
            };
            // The object was built at the arguments its type has. One that is
            // the erased value (`Emitter<unknown>`, or an emitter of functions)
            // is what the class's parameter is there, whatever the argument's
            // own type would make of it.
            let Some(mut at_receiver) =
                stated.or_else(|| self.as_the_receiver_was_built(&ordered, instance))
            else {
                return Ok(None);
            };
            if !matches!(self.mir.types.get(target_ty), Some(Type::Function(_))) {
                return Ok(crate::generic_bindings::substituted_type_id_interning(
                    self.mir,
                    target_ty,
                    &at_receiver,
                )
                .map(StaticArgumentKind::AtType));
            }
            // The adapter takes the parameters from the bindings, never from a
            // function type at these arguments. The program need not spell one:
            // `(state: S) => R` on a `Store<{ n: number }>`, whose `R` is the
            // method's own. And it would not say that the class borrows its `S`.
            bind_own_params(&mut at_receiver, function, &ordered, pinned);
            return Ok(Some(StaticArgumentKind::ClassCallback {
                target_ty,
                bindings: at_receiver,
            }));
        };
        let Some(Type::Class { name, args }) = self.mir.types.get(instance) else {
            return Ok(None);
        };
        if *name != class || args.len() != ordered.len() {
            return Ok(None);
        }
        let Some(bound) = args.get(position).copied() else {
            return Ok(None);
        };
        Ok(match self.mir.types.get(bound) {
            Some(Type::TypeParam { name: held }) => {
                (!self.current_function_type_params().contains(held))
                    .then_some(StaticArgumentKind::Erased)
            }
            Some(_) => Some(StaticArgumentKind::AtType(bound)),
            None => None,
        })
    }

    /// `bindings`, where `instance` gives some of the callee class's parameters
    /// `ordered` a type the caller spells with its own: `super.add(kid)` inside
    /// `Tab<T> extends Tree<T>` takes `Tree<T>` at `Tab`'s `T`. `None` when a
    /// parameter stays unbound.
    fn at_the_callers_generics(
        &self,
        ordered: &[Symbol],
        instance: TypeId,
        mut bindings: CalleeTypeParamBindings,
    ) -> Option<CalleeTypeParamBindings> {
        let Some(Type::Class { args, .. }) = self.mir.types.get(instance) else {
            return None;
        };
        let spelled = self.current_function_type_params();
        for (name, arg) in ordered.iter().zip(args) {
            if crate::generic_bindings::type_mentions_only_params(self.mir, *arg, &spelled) {
                bindings.state(*name, *arg);
            }
        }
        bindings.all_concrete().then_some(bindings)
    }

    /// The type parameters `ordered` of a class at its instance `instance`,
    /// each the instance holds erased being the erased value: `Pair<unknown,
    /// string>` gives `swap(): Pair<B, A>` a `Pair<string, unknown>`. `None`
    /// where `instance` is no instance of the class.
    fn as_the_receiver_was_built(
        &self,
        ordered: &[Symbol],
        instance: TypeId,
    ) -> Option<CalleeTypeParamBindings> {
        let held = match self.mir.types.get(instance) {
            Some(Type::Class { args, .. }) => args.len(),
            _ => return None,
        };
        let carrier = self.mir.types.intern_late(Type::Unknown);
        (held == ordered.len()).then(|| {
            bind_class_type_params(self.mir, ordered, instance, self).erased_pinned_to(carrier)
        })
    }

    /// Return whether `ty` mentions any of `names` anywhere in its structure,
    /// including generic class arguments, `Map` keys and values, and generator
    /// yields (see [`type_param_occurs`]).
    ///
    /// This function's one "mentions a type parameter" walk. A narrower copy
    /// that stopped at class arguments once decided the mutable-list adapter's
    /// return: `takeHeld<T>(arr: T[]): Holder<T>` called on a `number[]` was
    /// treated as a concrete return and rebuilt field by field through a bogus
    /// `SmeltUnknown` extraction against the already-concrete `Holder<f64>`.
    pub(super) fn type_mentions_any(&self, ty: TypeId, names: &HashSet<Symbol>) -> bool {
        names
            .iter()
            .any(|name| type_param_occurs(self.mir, ty, *name))
    }

    /// Decide whether one static call really monomorphizes a generic callee at
    /// the caller's concrete types.
    ///
    /// The return shape is not an input to the decision: what licenses passing an
    /// argument through concretely is that *this call site pins every one of the
    /// callee's type parameters*, not what the callee happens to return. The
    /// substituted return type falls out of the same bindings
    /// ([`CallMonomorphization::return_ty`]), which is how a composite
    /// `T[] -> T[]` callee becomes usable at all.
    ///
    /// # Which type arguments
    ///
    /// A parameter is what the source's checker resolved it to, where the call
    /// states that ([`Self::stated_type_arguments`]): in `put<T>(m: Map<string,
    /// T>, value: T)` on a `Map<string, number | string>`, `T` is the union and
    /// the `1` passed for `value` is converted to it. An argument that is not
    /// exactly its parameter is converted only where that keeps the object it
    /// is ([`crate::generic_bindings::injects`]): a `number[]` at a `(number |
    /// string)[]` parameter would be a copy, and the callee's writes would be
    /// lost. Such a call, and a parameter with no stated type, is decided from
    /// the arguments: the containers first, which Rust cannot convert, then the
    /// values, which it can.
    ///
    /// Accepts only when every one of the following holds; otherwise this call
    /// site demotes to the ordinary erased path, which is unchanged. Demotion is
    /// per *call site*, never per function: the callee stays generic and other
    /// sites keep instantiating it at `SmeltUnknown`, which its emitted bounds
    /// already satisfy.
    ///
    /// 1. the crate decided to emit this callee with real Rust generics
    ///    ([`Self::callee_free_function_type_params`]). A callee demoted by the
    ///    crate-wide gate — including every callback-bearing one, which the
    ///    callback gate still rejects — never reaches the rest of this check;
    /// 2. the arguments of a rest parameter are packed in one list, so
    ///    parameters and arguments correspond by position;
    /// 3. no parameter position that mentions a type parameter is left to the
    ///    trailing default-argument loop, which renders the *erased* default and
    ///    would pin the parameter to `SmeltUnknown`, but for one that may be
    ///    absent, whose `None` is of any type;
    /// 4. every type parameter the callee declares as a Rust generic is
    ///    `Concrete`. An `Unbound` parameter is
    ///    precisely "rustc has nothing to infer from" — passing through anyway
    ///    is E0282/E0283, so the site demotes instead. No `T | null` inside the
    ///    signature is bound to a type that has `undefined` outside
    ///    ([`crate::generic_bindings::moves_absence`]);
    /// 5. every parameter position mentioning a type parameter is its argument's
    ///    type under the bindings, or takes the argument converted to it
    ///    (above);
    /// 6. the substituted return type is an interned MIR type, so the call's own
    ///    Rust type can be named rather than guessed.
    pub(super) fn decide_call_monomorphization(
        &self,
        call: StaticCall<'_>,
    ) -> Result<Option<CallMonomorphization>, EmitError> {
        let StaticCall { function, args, .. } = call;
        // (1) — the crate-wide generic-emission decision.
        let own_params = self.callee_free_function_type_params(function);
        if own_params.is_empty() {
            return Ok(None);
        }
        // (2) — a rest parameter lines up with the one list its arguments are
        // packed in.
        if let Some(rest) = function.rest {
            let packed = args.len() == function.params.len()
                && args.get(rest).is_some_and(|arg| {
                    self.operand_ty(arg)
                        .is_ok_and(|ty| matches!(self.mir.types.get(ty), Some(Type::List(_))))
                });
            if !packed {
                return Ok(None);
            }
        }
        let emitted_params =
            self.emitted_function_param_types(&self.emitted_signature_key(function)?)?;

        // Only the parameters the callee actually LIFTS may be bound here. A
        // parameter that erases is rendered `SmeltUnknown` in the emitted
        // signature, so binding it to the type TypeScript inferred describes a
        // signature that was never emitted. es-toolkit's `countBy<T, K extends
        // PropertyKey>` erases `K`, and binding `K = string` from the call site
        // made the callback adapter declare `-> String` against a callee whose
        // bound reads `Fn(..) -> SmeltUnknown` (E0271), and the result local
        // `SmeltRecord<String, f64>` against a returned `SmeltJsMap<SmeltUnknown,
        // f64>` (E0308).
        let liftable = self.context.lifted_type_params(function.id);
        let mut type_params = function
            .type_params
            .iter()
            .map(|param| param.name)
            .filter(|name| liftable.contains(name))
            .collect::<Vec<_>>();
        if type_params.is_empty() {
            return Ok(None);
        }
        let mut declared = Vec::new();
        let mut actual = Vec::new();
        for (index, param) in function.params.iter().enumerate() {
            let local_ty = self.function_local_decl(function, *param)?.ty;
            let target_ty = emitted_params
                .as_ref()
                .and_then(|params| params.get(index).copied())
                .unwrap_or(local_ty);
            let Some(arg) = args.get(index) else {
                // (3) — an omitted argument in a generic-mentioning position
                // would be rendered as the erased default. One that is absent
                // is `None` whatever the others pin.
                if self.type_mentions_any(target_ty, &own_params)
                    && !matches!(self.mir.types.get(target_ty), Some(Type::Optional(..)))
                {
                    return Ok(None);
                }
                declared.push(target_ty);
                actual.push(None);
                continue;
            };
            declared.push(target_ty);
            actual.push(Some(self.operand_ty(arg)?));
        }

        // A method's parameters may also spell its CLASS's type parameters
        // (`class Box<T> { wrap<U>(f: (v: T) => U): U }`), which the receiver
        // pins: its Rust type is already `Box<f64>`. Binding them too (from
        // the receiver seen as an instance of the declaring class, so an
        // inherited copy on `Sub extends Box<number>` binds `T = number`) lets
        // `f` be checked and rendered at `(v: f64) => U` instead of demoting
        // the whole call to the erased signature (E0631 against `&dyn Fn(&T)`).
        if let HirOrigin::ClassMethod { .. } = function.origin
            && let Some(Some(receiver_ty)) = actual.first().copied()
            && let Some(instance) = self.declaring_class_instantiation(function, receiver_ty)
        {
            // Only a class parameter the method's own signature spells (past
            // the receiver, which spells them all) is bound: the call renders
            // nothing else at it. Binding the rest required the receiver to
            // pin them too, so a `Context` whose arguments TypeScript defaults
            // to `any` (`Context<any, any, {}>`) demoted every call of a
            // generic method that never mentions them (hono's
            // `c.json<T>(object: T)`), erasing `T` at the site.
            let signature_spells = |name: Symbol| {
                declared
                    .iter()
                    .skip(1)
                    .chain([&function.return_ty])
                    .any(|ty| type_param_occurs(self.mir, *ty, name))
            };
            let class_params: Vec<Symbol> = self
                .callee_class_type_param_names(function)
                .into_iter()
                .filter(|name| signature_spells(*name))
                .collect();
            if !class_params.is_empty() {
                type_params.extend(class_params);
                if let Some(first) = actual.first_mut() {
                    *first = Some(instance);
                }
            }
        }
        // A record seen in place as the parameter's record is one of that type.
        let seen: Vec<Option<TypeId>> = declared
            .iter()
            .zip(&actual)
            .map(|(target_ty, supplied)| {
                supplied.map(|own| self.seen_type(own, *target_ty).unwrap_or(own))
            })
            .collect();
        let caller_generics = self.current_function_type_params();
        let evidence = |positions: &[Option<TypeId>]| {
            crate::generic_bindings::collect_bindings_from_types_in_scope(
                self.mir,
                &type_params,
                &declared,
                positions,
                &caller_generics,
                self,
            )
        };
        let mut from_arguments = evidence(&seen);
        // A container is one Rust type on both sides of the call, so what it
        // holds decides where a value beside it disagrees.
        let containers: Vec<Option<TypeId>> = declared
            .iter()
            .zip(&seen)
            .map(|(target_ty, supplied)| supplied.filter(|_| self.is_shared_container(*target_ty)))
            .collect();
        from_arguments.settle_conflicts_with(&evidence(&containers));
        // A lifted parameter only the return spells is bound from the call's
        // destination, which holds the instance the checker resolved.
        let return_only: Vec<Symbol> =
            crate::generic_lifting::return_only_type_params(self.mir, function)
                .into_iter()
                .filter(|name| type_params.contains(name))
                .collect();
        // A call of an async function gives a promise of what it returns.
        let answered = call.dest.map(|dest| match self.mir.types.get(dest) {
            Some(Type::Future(settled)) if function.is_async => *settled,
            _ => dest,
        });
        if let (false, Some(destination)) = (return_only.is_empty(), answered) {
            from_arguments.observe_all(&crate::generic_lifting::return_only_bindings(
                self.mir,
                function,
                &return_only,
                destination,
                &caller_generics,
            ));
        }
        let named = self.params_named_at(function, call.args.len())?;
        // The destination's wider types come before the ones the call states.
        let widened = self.widened_type_arguments(call).unwrap_or_default();
        if !widened.is_empty() {
            let mut bindings = from_arguments.clone();
            for (name, ty) in self.stated_type_arguments(call).into_iter().chain(widened) {
                bindings.state(name, ty);
            }
            self.name_open_params(&named, &mut bindings)?;
            let site = PinnedSite {
                function,
                own_params: &own_params,
                declared: &declared,
                actual: &actual,
            };
            if let Some(pinned) = self.pin_call(&site, bindings)? {
                return Ok(Some(pinned));
            }
        }
        let mut stated = from_arguments.clone();
        for (name, ty) in self.stated_type_arguments(call) {
            stated.state(name, ty);
        }
        for name in self.answered_erased(call)? {
            stated.state(name, self.type_id(Type::Unknown)?);
        }
        self.name_open_params(&named, &mut stated)?;
        self.name_open_params(&named, &mut from_arguments)?;
        let site = PinnedSite {
            function,
            own_params: &own_params,
            declared: &declared,
            actual: &actual,
        };
        if stated != from_arguments
            && let Some(pinned) = self.pin_call(&site, stated)?
        {
            return Ok(Some(pinned));
        }
        if self.may_hold_beyond(call, &declared) {
            return Ok(None);
        }
        self.pin_call(&site, from_arguments)
    }

    /// The type parameters of `function` a call names
    /// ([`crate::generic_lifting::named_type_params`]).
    fn named_type_params(&self, function: &MirFunction) -> Vec<Symbol> {
        crate::generic_lifting::named_type_params(
            self.mir,
            function,
            &self.context.owned_callback_params,
            self.context.type_param_elision(),
        )
    }

    /// The type parameters `call` gives the erased value to, whatever it states
    /// for them: no argument it passes holds one, and its answer goes to an
    /// erased slot. `orDefault<number>(null) === undefined` leaves out the
    /// fallback it answers, and only the erased value can say so.
    fn answered_erased(&self, call: StaticCall<'_>) -> Result<Vec<Symbol>, EmitError> {
        let is_erased = call
            .dest
            .is_some_and(|ty| matches!(self.mir.types.get(ty), Some(Type::Unknown)));
        if !is_erased || call.args.len() >= call.function.params.len() {
            return Ok(Vec::new());
        }
        let mut open = self.params_open_at(call.function, call.args.len())?;
        open.retain(|name| type_param_occurs(self.mir, call.function.return_ty, *name));
        Ok(open)
    }

    /// The type parameters a call of `function` with its first `supplied`
    /// arguments names: those every call does, and those only the arguments it
    /// leaves out mention (`maybe::<f64>(None)`).
    pub(super) fn params_named_at(
        &self,
        function: &MirFunction,
        supplied: usize,
    ) -> Result<Vec<Symbol>, EmitError> {
        let mut named = self.named_type_params(function);
        if supplied < function.params.len() {
            for name in self.params_open_at(function, supplied)? {
                if !named.contains(&name) {
                    named.push(name);
                }
            }
        }
        Ok(named)
    }

    /// The type parameters of `function` none of its first `supplied`
    /// parameters mentions.
    fn params_open_at(
        &self,
        function: &MirFunction,
        supplied: usize,
    ) -> Result<Vec<Symbol>, EmitError> {
        let passed = function
            .params
            .iter()
            .take(supplied)
            .map(|param| Ok(self.function_local_decl(function, *param)?.ty))
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(function
            .type_params
            .iter()
            .map(|param| param.name)
            .filter(|name| {
                !passed
                    .iter()
                    .any(|ty| type_param_occurs(self.mir, *ty, *name))
            })
            .collect())
    }

    /// Bind each of `named` that nothing binds to the erased value, which is
    /// what the call names it as.
    fn name_open_params(
        &self,
        named: &[Symbol],
        bindings: &mut CalleeTypeParamBindings,
    ) -> Result<(), EmitError> {
        for name in named {
            if matches!(bindings.get(*name), Some(known) if !matches!(known, TypeParamBinding::Concrete(_)))
            {
                bindings.state(*name, self.type_id(Type::Unknown)?);
            }
        }
        Ok(())
    }

    /// Whether `call` states a type argument no Rust generic can be instantiated
    /// at (`number | null`) for a record whose properties may hold more than the
    /// argument's own type says (`crate::stray_storage`): the types of the
    /// arguments alone would be too narrow, so the callee takes the erased value.
    fn may_hold_beyond(&self, call: StaticCall<'_>, declared: &[TypeId]) -> bool {
        let holds = declared.iter().any(|ty| {
            matches!(self.mir.types.get(*ty), Some(Type::Class { name, .. })
                if self.context.strays().leaves_any(*name))
        });
        let own = self.mir.own_type_params(call.function);
        let resolved = own.iter().filter(|param| {
            matches!(
                call.stated.of(param.name),
                Some(TypeArgumentValue::Resolved(_))
            )
        });
        holds && resolved.count() > self.stated_type_arguments(call).len()
    }

    /// The type parameters of `call`'s callee its destination has at a wider
    /// type than the call states, with that type; or why the call keeps the
    /// types it states (`crate::destination_instances`).
    pub(super) fn widened_type_arguments(
        &self,
        call: StaticCall<'_>,
    ) -> Result<Vec<(Symbol, TypeId)>, KeptInstance> {
        call.dest.map_or_else(
            || Ok(Vec::new()),
            |destination| {
                self.as_destined(call, |destined| {
                    instance_at_destination(self.mir, destined, destination)
                })
            },
        )
    }

    /// `call` as `crate::destination_instances` reads it.
    pub(super) fn as_destined<R>(
        &self,
        call: StaticCall<'_>,
        read: impl FnOnce(DestinedCall<'_>) -> R,
    ) -> R {
        let args: Vec<Option<TypeId>> = call
            .args
            .iter()
            .map(|arg| self.operand_ty(arg).ok())
            .collect();
        read(DestinedCall {
            function: call.function,
            args: &args,
            stated: call.stated,
            language: self.function.language,
            spelled: &self.current_function_type_params(),
        })
    }

    /// The type each parameter of `call`'s callee is stated to be, for the ones
    /// whose stated type this call can be instantiated at
    /// ([`Self::instantiable`]).
    pub(super) fn stated_type_arguments(&self, call: StaticCall<'_>) -> Vec<(Symbol, TypeId)> {
        let params = self.mir.own_type_params(call.function);
        if params.is_empty() {
            return Vec::new();
        }
        let aligned;
        let stated = if call.stated.fit(params) {
            call.stated
        } else {
            aligned = call
                .stated
                .for_params(params, &self.mir.types, &self.mir.symbols);
            &aligned
        };
        params
            .iter()
            .filter_map(|param| match stated.of(param.name)? {
                TypeArgumentValue::Resolved(ty) => Some((param.name, self.instantiable(ty)?)),
                TypeArgumentValue::Unresolved(_) => None,
            })
            .collect()
    }

    /// `stated` as a type of this program, when a Rust generic can be
    /// instantiated at it here.
    ///
    /// `None` for a type with an erased part. An erased part does not say that
    /// the source wrote `unknown` there (`any` is lowered to it too), and the
    /// arguments may know better. `None` for a union the program has no value
    /// of, which has no generated enum. A type holding a `T | null` is one like
    /// any other: a callee that erases its `T` is told which absent value it
    /// holds (`super::absence_policy`).
    fn instantiable(&self, stated: TypeId) -> Option<TypeId> {
        let ty = self.mir.types.settled(stated);
        let kind = self.mir.types.get(ty)?;
        if let Type::TypeParam { name } = kind {
            return self
                .current_function_type_params()
                .contains(name)
                .then_some(ty);
        }
        if let Type::Union(_) = kind {
            return (!TypeInterner::is_mentioned(ty)
                && !crate::generic_bindings::actual_type_is_erased(self.mir, ty, self))
            .then_some(ty);
        }
        let erased_class = matches!(kind, Type::Class { name, .. }
            if crate::classes::class_name_renders_erased(self.mir, *name));
        if erased_class
            || matches!(
                kind,
                Type::Unknown | Type::Never | Type::IndexedAccess { .. }
            )
        {
            return None;
        }
        let rebuilt = kind.try_map_children(|child| self.instantiable(child))?;
        if rebuilt == *kind && !TypeInterner::is_mentioned(ty) {
            return Some(ty);
        }
        Some(self.mir.types.intern_late(rebuilt))
    }

    /// Whether the generic that `function` emits for `param` can be a `ty`: it
    /// has the trait of the parameter's bound, where that names members.
    fn takes_bound(
        &self,
        function: &MirFunction,
        param: &smelt_hir::TypeParamDef,
        ty: TypeId,
    ) -> bool {
        let Some(bound) = crate::bound_traits::constraint_bound(self.mir, param.constraint) else {
            return true;
        };
        // A parameter that is erased has no bound to meet.
        !self
            .context
            .lifted_type_params(function.id)
            .contains(&param.name)
            || self.has_bound(ty, bound)
    }

    /// Whether an argument of type `ty`, whose parameter alone spells the type
    /// parameter `name` ([`Self::argument_binds_alone`]), is passed as it is.
    /// A function is not: an `Rc<dyn Fn(..)>` has no trait of a Rust generic's
    /// ([`Self::pin_call`]).
    pub(super) fn argument_binds_itself(
        &self,
        function: &MirFunction,
        (index, name): (usize, Symbol),
        ty: TypeId,
    ) -> Result<bool, EmitError> {
        let takes = function
            .type_params
            .iter()
            .find(|param| param.name == name)
            .is_none_or(|param| self.takes_bound(function, param, ty))
            && !crate::generic_lifting::holds_bare_function(self.mir, ty);
        Ok(takes && self.argument_binds_alone(function, index, name)?)
    }

    /// Whether the emitted signature of `function` spells its type parameter
    /// `name` at parameter `index` and nowhere else.
    ///
    /// Rust then takes it from that argument alone, so a call that pins nothing
    /// still passes the argument at its own type: `fill<T, U>(xs: (T | U)[],
    /// value: U)` whose `T` stays erased emits an erased list and a `value: U`,
    /// and the string passed for `value` stays a string.
    fn argument_binds_alone(
        &self,
        function: &MirFunction,
        index: usize,
        name: Symbol,
    ) -> Result<bool, EmitError> {
        // A parameter the callee does not lift is erased in its signature.
        if !self.context.lifted_type_params(function.id).contains(&name) {
            return Ok(false);
        }
        let generics = self.callee_free_function_type_params(function);
        let mut others = generics.clone();
        others.remove(&name);
        let key = self.emitted_signature_key(function)?;
        let emitted = self.emitted_function_param_types(&key)?;
        let returned = self
            .emitted_function_return_type(&key)
            .unwrap_or(function.return_ty);
        let slots = function.params.iter().enumerate().map(|(slot, param)| {
            match emitted
                .as_ref()
                .and_then(|params| params.get(slot).copied())
            {
                Some(ty) => Ok((slot, ty)),
                None => Ok((slot, self.function_local_decl(function, *param)?.ty)),
            }
        });
        for slot in slots {
            let (position, ty) = slot?;
            if position != index && self.renders_param(ty, name, (&generics, &others))? {
                return Ok(false);
            }
        }
        Ok(!self.renders_param(returned, name, (&generics, &others))?)
    }

    /// The type `call` gives each type parameter of its callee, in the order
    /// they are declared: what it pins, or where it pins nothing the type of the
    /// argument that alone decides it ([`Self::argument_binds_alone`]).
    pub(super) fn given_types(
        &self,
        call: StaticCall<'_>,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Vec<Option<TypeId>>, EmitError> {
        let function = call.function;
        let mut given = CallMonomorphization::given(pinned, function);
        if pinned.is_some() {
            return Ok(given);
        }
        for (index, (param, arg)) in function.params.iter().zip(call.args).enumerate() {
            let slot_ty = self.function_local_decl(function, *param)?.ty;
            if let Some(Type::TypeParam { name }) = self.mir.types.get(slot_ty)
                && let Some(position) = function
                    .type_params
                    .iter()
                    .position(|own| own.name == *name)
                && let Some(slot) = given.get_mut(position)
                && let ty = self.operand_ty(arg)?
                && self.argument_binds_itself(function, (index, *name), ty)?
            {
                *slot = Some(ty);
            }
        }
        Ok(given)
    }

    /// Whether a callee emitting `generics` spells `name` where it renders
    /// `ty`; `others` is `generics` without it.
    fn renders_param(
        &self,
        ty: TypeId,
        name: Symbol,
        (generics, others): (&HashSet<Symbol>, &HashSet<Symbol>),
    ) -> Result<bool, EmitError> {
        if !type_param_occurs(self.mir, ty, name) {
            return Ok(false);
        }
        if matches!(self.mir.types.get(ty), Some(Type::Function(_))) {
            return Ok(true);
        }
        // Two spellings to compare, neither of them emitted: what they record
        // (the parameter erased in the second) is not in the program.
        let mark = self.context.minted.mark();
        let with = self.rust_type(ty, false, &TypeSubstitution::callee_emission(generics))?;
        let without = self.rust_type(ty, false, &TypeSubstitution::callee_emission(others))?;
        self.context.minted.rollback_to(&mark);
        Ok(with.as_str() != without.as_str())
    }

    /// Whether a parameter declared `ty` takes an object by reference that
    /// Rust cannot convert to another element type without copying it.
    fn is_shared_container(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(
                Type::List(_)
                    | Type::Set(_)
                    | Type::Dict(..)
                    | Type::JsMap(..)
                    | Type::Class { .. }
            )
        )
    }

    /// The instantiation `bindings` gives a call, when the call can be made at
    /// it: conditions 4 to 6 of [`Self::decide_call_monomorphization`].
    fn pin_call(
        &self,
        site: &PinnedSite<'_>,
        mut bindings: CalleeTypeParamBindings,
    ) -> Result<Option<CallMonomorphization>, EmitError> {
        let PinnedSite {
            function,
            own_params,
            declared,
            actual,
        } = *site;
        // (4) — every type parameter pinned, or the site demotes.
        if !bindings.all_concrete() {
            return Ok(None);
        }
        // A function value (`same(callback)`) is an `Rc<dyn Fn(..)>`, which has
        // none of the traits a Rust generic is bounded by (`Default`,
        // `IntoSmeltUnknown`, `SmeltFromUnknown`), and a list or a map of
        // functions has them only when its elements do: this call passes it as
        // the erased value, and the others keep their types.
        if bindings
            .concrete()
            .any(|ty| crate::generic_lifting::holds_bare_function(self.mir, ty))
        {
            return Ok(None);
        }
        // Nor is there one at a type without the trait of the parameter's bound:
        // this call looks the members up on the erased value.
        if function
            .type_params
            .iter()
            .any(|param| match bindings.get(param.name) {
                Some(TypeParamBinding::Concrete(ty)) => !self.takes_bound(function, param, ty),
                _ => false,
            })
        {
            return Ok(None);
        }
        // (4b) — the instantiated signature keeps each absent value in the
        // layer its type says. A `T | null` the call answers moves its layers
        // where it is stored (`settled_type_argument_layers`), and one it takes
        // where the argument is converted to the instantiated type.
        let declared_return = self
            .emitted_function_return_type(&self.emitted_signature_key(function)?)
            .unwrap_or(function.return_ty);
        let is_own_null = |ty: TypeId| {
            matches!(
                self.mir.types.get(ty),
                Some(Type::Optional(inner, _))
                    if matches!(self.mir.types.get(*inner), Some(Type::TypeParam { .. }))
            )
        };
        if declared
            .iter()
            .chain([&declared_return])
            .filter(|ty| !is_own_null(**ty))
            .any(|ty| crate::generic_bindings::moves_absence(self.mir, *ty, &bindings))
        {
            return Ok(None);
        }
        // (5) — each generic-mentioning parameter takes its argument.
        for (target_ty, supplied) in declared.iter().zip(actual) {
            let Some(actual_ty) = *supplied else {
                continue;
            };
            // A callback position is rendered through the call-site adapter,
            // which DECLARES the callee's substituted parameter types, so it
            // needs no exact match to pin anything — but only once every
            // parameter it mentions is already pinned by a value position, so
            // rustc still has a direct argument to infer from. (`sumBy(items,
            // item => ..)` inside `meanBy<T>`: the one-argument arrow is
            // adapted to the two-argument callback, and `T` comes from `items`.)
            //
            // Its parameters may differ, and its return where the slot's spells
            // no type parameter. A parameter accepts more than the pinned type,
            // but a return that spells `T` is a further candidate for it:
            // TypeScript widens `T` to `unknown` for a callback returning
            // `unknown`, and the adapter would convert that value to the pinned
            // type instead of carrying it.
            let adapted_callback = callback_return_fits(self.mir, *target_ty, actual_ty, &bindings)
                && type_params_pinned_by_values(self.mir, declared, actual, *target_ty, &bindings);
            // A callback that is exact wherever its slot spells a parameter
            // pins those parameters itself, and the adapter converts the
            // rest (`callback_matches_where_bound`).
            if self.type_mentions_any(*target_ty, own_params)
                && !self.argument_injects(*target_ty, actual_ty, &bindings)
                && !self.enters_generic_union(*target_ty, actual_ty, &bindings)
                && !adapted_callback
                && !substitution_matches(self.mir, *target_ty, actual_ty, &bindings)
                && self
                    .passed_as_stored(*target_ty, actual_ty, &bindings)
                    .is_none()
                && !crate::generic_bindings::callback_matches_where_bound(
                    self.mir, *target_ty, actual_ty, &bindings,
                )
                && !self.callback_answers_union(*target_ty, actual_ty, &bindings)
                && self
                    .record_with_erased_params(function, *target_ty, actual_ty, &bindings)?
                    .is_none()
            {
                return Ok(None);
            }
        }
        // (6) — the call's own Rust type must be nameable.
        // A union whose arms the bindings change, returned bare (`pick<T>(..):
        // T | string` called at `T = number`) or inside a container (`(T |
        // string)[]`), is the callee's generic enum at the bound arguments
        // (`SmeltUnionN<f64>`), which names no planned MIR type: the call keeps
        // the declared union, and the result converts arm by arm with these
        // bindings (`call_result_at`).
        let return_ty = match substituted_type_id(self.mir, declared_return, &bindings) {
            Some(return_ty) => return_ty,
            // A return spelling an argument list (`(...args: FArgs) => FRet`,
            // `docs/design/variadic-callable-generics.md`) is instantiated at a
            // tuple only codegen binds: the parts of a lifted callable view
            // are never bound by the frontend, so no earlier phase interned it.
            None if crate::generic_bindings::spells_argument_list(self.mir, declared_return) => {
                match crate::generic_bindings::substituted_type_id_interning(
                    self.mir,
                    declared_return,
                    &bindings,
                ) {
                    Some(return_ty) => return_ty,
                    None => return Ok(None),
                }
            }
            None => {
                match crate::generic_bindings::substituted_around_unions(
                    self.mir,
                    declared_return,
                    &bindings,
                    &|ty| self.is_generic_union(ty),
                ) {
                    Some(return_ty) => return_ty,
                    None => return Ok(None),
                }
            }
        };
        bindings.declare_erased(function.type_params.iter().map(|param| param.name));
        Ok(Some(CallMonomorphization {
            bindings,
            return_ty,
        }))
    }

    /// Whether an argument of type `actual` is converted to the parameter
    /// `declared` under `bindings` and stays the object it is.
    fn argument_injects(
        &self,
        declared: TypeId,
        actual: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> bool {
        crate::generic_bindings::substituted_type_id_interning(self.mir, declared, bindings)
            .is_some_and(|target| {
                crate::generic_bindings::injects(self.mir, self.function.language, actual, target)
                    || self.record_fits(actual, target)
                    || self.is_one_object_at(actual, target)
            })
    }

    /// The record that the parameter `declared` of `function` takes at a call that
    /// gives the type parameters `bindings`, where the function keeps some of them
    /// and erases others that `declared` names: `Ctx<Person, unknown>` for the
    /// `Ctx<This, V>` of a function that only prints its `V`. `None` where
    /// `declared` names no erased one, or `actual` is no record of its kind.
    ///
    /// Behavior: the argument is converted as it is for a function that erases
    /// them all. Type preservation: what the function keeps stays typed.
    pub(super) fn record_with_erased_params(
        &self,
        function: &MirFunction,
        declared: TypeId,
        actual: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Result<Option<TypeId>, EmitError> {
        let kept = self.context.lifted_type_params(function.id);
        let own = function.type_params.iter().map(|param| param.name);
        let erased: HashSet<Symbol> = own.filter(|name| !kept.contains(name)).collect();
        if !self.type_mentions_any(declared, &erased)
            || !self.is_one_type_at_other_arguments(actual, declared)
        {
            return Ok(None);
        }
        let mut given = bindings.clone();
        given.declare_erased(erased);
        let at = given.erased_pinned_to(self.type_id(Type::Unknown)?);
        Ok(crate::generic_bindings::substituted_type_id_interning(
            self.mir, declared, &at,
        ))
    }

    /// The type a call site renders an argument at, for a callee parameter
    /// declared `declared`: with the callee's own type parameters replaced by
    /// the call's bindings when the call monomorphizes the callee, otherwise
    /// `declared` itself.
    fn own_generic_target(
        &self,
        declared: TypeId,
        monomorphization: Option<&CallMonomorphization>,
    ) -> TypeId {
        monomorphization
            .and_then(|pinned| {
                crate::generic_bindings::substituted_type_id_interning(
                    self.mir,
                    declared,
                    &pinned.bindings,
                )
            })
            .unwrap_or(declared)
    }

    /// How a constructor or method argument crosses to a callee parameter type,
    /// keeping the value concrete when the parameter is one of the callee
    /// class's own generic type parameters.
    ///
    /// A call such as `new Box<number>(3)` monomorphizes the emitted
    /// `impl<T> Box<T>` to `Box<f64>`, so the constructor parameter `value: T`
    /// resolves to `f64` at this site. Coercing the argument against the bare
    /// `TypeParam` target would erase it to `SmeltUnknown` (the calling function
    /// has no `T` in scope), producing a type mismatch against the generic
    /// parameter. Instead the argument is passed through at its own concrete
    /// type and Rust infers the class type argument from the value, which is the
    /// point of emitting real generics rather than erasing them.
    fn class_argument_kind(
        &self,
        arg: &Operand,
        target_ty: TypeId,
        class_type_params: &HashSet<Symbol>,
    ) -> Result<StaticArgumentKind, EmitError> {
        self.class_argument_kind_with(
            arg,
            target_ty,
            class_type_params,
            (&[target_ty], &[Some(self.operand_ty(arg)?)]),
            &HashMap::new(),
        )
    }

    /// [`Self::class_argument_kind`], with `evidence` (every
    /// declared parameter type and argument type of the call) binding the
    /// callee's parameters jointly instead of from this argument alone.
    ///
    /// A constructor call binds its class's parameters from all its
    /// arguments, as Rust's inference does: `new ValueSetter<Value>(
    /// result.value, this.validate, this.set, ..)` binds `ValueSetter`'s
    /// `Value` from `result.value` even where `this.set` (an erased method
    /// value) carries no evidence of its own. Bound from that argument alone,
    /// the callback slot kept the callee's unbound `Value` and its adapter
    /// took `&SmeltUnknown` against the instantiated `&Value` (E0308).
    ///
    /// A parameter no argument binds is what `instance`, the one the call
    /// builds, has for it: a `YearParser extends Parser<number>` handed to
    /// `new Forwarding(inner)`, whose parameter is a `Parser<T>`, does not
    /// spell `T`, and enters the `Forwarding<number>` as a `Parser<number>`.
    fn class_argument_kind_with(
        &self,
        arg: &Operand,
        target_ty: TypeId,
        class_type_params: &HashSet<Symbol>,
        (declared_evidence, actual_evidence): (&[TypeId], &[Option<TypeId>]),
        instance: &HashMap<Symbol, Option<TypeId>>,
    ) -> Result<StaticArgumentKind, EmitError> {
        if let Some(Type::TypeParam { name }) = self.mir.types.get(target_ty)
            && class_type_params.contains(name)
        {
            let source_ty = self.operand_ty(arg)?;
            // A `TypeParam` source is already the class generic itself (e.g. one
            // generic method forwarding to another); pass it straight through.
            // Any concrete source is bound to the class type argument by Rust
            // inference, so rendering it at its own type keeps it concrete.
            return Ok(StaticArgumentKind::CalleeGeneric { source_ty });
        }
        // The same rule one level down. A constructor or method parameter can
        // MENTION the callee's type parameters without being one — `class
        // Pair<A> { constructor(left: Cell<A>) }` declares `Cell<A>` — and the
        // declared spelling is the only thing MIR hands this site: nothing
        // substituted `A`. Coercing the argument to it asks for a `Cell<A>`
        // where a `Cell<f64>` is in hand, and the record adapter dutifully
        // rebuilds the struct with its `value` field erased to `SmeltUnknown`
        // (round 32, "a record rebuilt at a substituted argument erases its
        // field").
        //
        // The argument's own type is the evidence Rust's inference would use,
        // so bind the callee's parameters from the declared/actual pair and
        // coerce to the SUBSTITUTED parameter type. Where nothing is bound, the
        // declared type stays in charge.
        if !class_type_params.is_empty() {
            let declared_names = class_type_params.iter().copied().collect::<Vec<_>>();
            // A parameter bound to one of the CALLER's own generics is that
            // generic (`new Holder<Value>(.., this.validate)` inside
            // `Parser<Value>` binds `Holder`'s `Value` to `Parser`'s).
            let mut bindings = crate::generic_bindings::collect_bindings_from_types_in_scope(
                self.mir,
                &declared_names,
                declared_evidence,
                actual_evidence,
                &self.current_function_type_params(),
                self,
            );
            for (name, built) in instance {
                match built {
                    Some(ty)
                        if !matches!(bindings.get(*name), Some(TypeParamBinding::Concrete(_))) =>
                    {
                        bindings.state(*name, *ty);
                    }
                    Some(_) => {}
                    // Whatever an argument has for it, the instance takes the
                    // erased value: a `Rule<any>` built from a `(v: number) =>
                    // string` calls it with one.
                    None => bindings.state(*name, self.type_id(Type::Unknown)?),
                }
            }
            // A callback is adapted at this site, and the adapter DECLARES the
            // callee's parameter types: they are rendered through the bindings
            // (in the caller's scope), so they need no interned substituted
            // function type. Without them the class's own parameter renders
            // erased in the caller and the adapter takes `&SmeltUnknown` where
            // the constructor's `impl<Value>` expects `&Value` (E0631).
            if matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
                && self.type_mentions_any(target_ty, class_type_params)
                && class_type_params.iter().all(|name| {
                    !type_param_occurs(self.mir, target_ty, *name)
                        || matches!(bindings.get(*name), Some(TypeParamBinding::Concrete(_)))
                })
            {
                return Ok(StaticArgumentKind::ClassCallback {
                    target_ty,
                    bindings,
                });
            }
            if let Some(substituted) = crate::generic_bindings::substituted_type_id_interning(
                self.mir, target_ty, &bindings,
            ) && substituted != target_ty
            {
                return Ok(StaticArgumentKind::AtType(substituted));
            }
            // A union of the class's parameters is a generic enum, which only
            // the bindings name.
            let source_ty = self.operand_ty(arg)?;
            if source_ty != target_ty
                && self.type_mentions_any(target_ty, class_type_params)
                && let Some(kind) = self.class_union_kind(target_ty, source_ty, &bindings)
            {
                return Ok(kind);
            }
        }
        Ok(StaticArgumentKind::AtType(target_ty))
    }

    /// How an argument of type `source_ty` crosses to a parameter that holds a
    /// generic union of the callee's class: as it is, when that enum at
    /// `bindings` stores it already, or in the arm it enters. `None` when it
    /// does neither.
    fn class_union_kind(
        &self,
        target_ty: TypeId,
        source_ty: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Option<StaticArgumentKind> {
        if let Some(passed_ty) = self.passed_as_stored(target_ty, source_ty, bindings) {
            return Some(StaticArgumentKind::MonomorphizingPassthrough {
                source_ty: passed_ty,
            });
        }
        self.enters_generic_union(target_ty, source_ty, bindings)
            .then(|| StaticArgumentKind::GenericUnion {
                declared_ty: target_ty,
                bindings: Some(bindings.clone()),
            })
    }

    /// A callback argument whose parameter `target_ty` spells class type
    /// parameters `bindings` pins, adapted under those bindings.
    pub(super) fn class_callback_argument_expr(
        &self,
        arg: &Operand,
        target_ty: TypeId,
        bindings: &CalleeTypeParamBindings,
    ) -> Result<RustExpr, EmitError> {
        if let Some(adapter) = self.function_shape_adapter(arg, target_ty, false, Some(bindings))? {
            return Ok(adapter);
        }
        // An erased value (a method read as a value, `this.set` of a
        // generic method) has no shape of its own: it is extracted at
        // the parameter's type under this site's bindings.
        let arg_ty = self.operand_ty(arg)?;
        if crate::generic_bindings::actual_type_is_erased(self.mir, arg_ty, self)
            && let Some(Type::Function(declared_function)) = self.mir.types.get(target_ty)
        {
            let owned_function = declared_function.clone();
            // Rendered as the erased value it is. A method read
            // (`this.validate`) that no virtual slot stores is its
            // bound method value, never a field of the struct.
            let erased_value = match arg.place() {
                Some(Place::Field { base, field, .. }) => {
                    let base_place = Place::Local(*base);
                    let base_ty = self.place_ty(&base_place)?;
                    match self.mir.types.get(base_ty) {
                        Some(Type::Class { name, .. })
                            if self.find_class_method_function(*name, *field).is_some()
                                && !self.class_has_named_field(base_ty, *field) =>
                        {
                            let receiver = self.place_expr(&base_place)?;
                            match self.class_method_reference_expr(&receiver, base_ty, *field)? {
                                Some(method) => method,
                                None => self.value_at_type(arg, arg_ty)?,
                            }
                        }
                        _ => self.value_at_type(arg, arg_ty)?,
                    }
                }
                Some(Place::Local(_) | Place::Index { .. } | Place::Global { .. }) | None => {
                    self.value_at_type(arg, arg_ty)?
                }
            };
            return self.extract_function_with_bindings(
                &erased_value,
                target_ty,
                &owned_function,
                bindings,
            );
        }
        // Under this site's bindings the callback already has the
        // parameter's shape (`this.set` handed to `new ValueSetter<
        // Value>(..)` inside `Parser<Value>`: both `Value`s are the
        // caller's), so it passes as it is. Falling through instead
        // re-coerced it WITHOUT the bindings, and that adapter
        // declared the callee's `Value` erased (E0631).
        //
        // A slot that a nested base level stores holds the function at that
        // level's declaration, which is the parameter's: at its own type here
        // it would be adapted away from it.
        if self.nested_slot_declaration(arg)?.is_some()
            && let Some(slot) = arg.place()
        {
            return Ok(self.place_expr(slot)?.cloned_value());
        }
        self.value_at_type(arg, arg_ty)
    }

    /// How each argument of a constructor call crosses.
    ///
    /// The call builds the type its destination holds, so a class parameter is
    /// that instance's argument: `const b: Box<number | string> = new Box(1)`
    /// passes the union. Where the destination is no instance of the class, a
    /// parameter is what the call states, and then what the arguments bind,
    /// all of them at once ([`Self::class_argument_kind_with`]).
    pub(super) fn constructor_argument_kinds(
        &self,
        call: StaticCall<'_>,
    ) -> Result<Vec<StaticArgumentKind>, EmitError> {
        let StaticCall { function, args, .. } = call;
        let class_type_params = self.callee_class_type_params(function);
        let declared = args
            .iter()
            .zip(&function.params)
            .map(|(_, param)| Ok(self.function_local_decl(function, *param)?.ty))
            .collect::<Result<Vec<_>, EmitError>>()?;
        let actual = args
            .iter()
            .zip(&declared)
            .map(|(arg, _)| self.operand_ty(arg).map(Some))
            .collect::<Result<Vec<_>, _>>()?;
        let instance = self.built_instance(call);
        args.iter()
            .enumerate()
            .map(|(index, arg)| match declared.get(index) {
                Some(target_ty) => match self.built_argument_kind(arg, *target_ty, &instance)? {
                    _ if function.params.get(index).is_some_and(|param| {
                        self.parameter_needs_mutable_reference_in(function, *param)
                    }) =>
                    {
                        Ok(self.mutable_reference_kind(*target_ty, None))
                    }
                    Some(kind) => Ok(kind),
                    None => self.class_argument_kind_with(
                        arg,
                        *target_ty,
                        &class_type_params,
                        (&declared, &actual),
                        &instance,
                    ),
                },
                None => Ok(StaticArgumentKind::AsIs),
            })
            .collect()
    }

    /// Whether the constructor call `call` builds an instance that holds none
    /// of its class's parameters erased, so its arguments cross at their types.
    pub(super) fn builds_typed_instance(&self, call: StaticCall<'_>) -> bool {
        let instance = self.built_instance(call);
        !instance.is_empty() && instance.values().all(Option::is_some)
    }

    /// The type each class parameter has in the instance the constructor call
    /// `call` builds; `None` for one that instance holds erased. Empty where
    /// neither the destination nor the call says.
    fn built_instance(&self, call: StaticCall<'_>) -> HashMap<Symbol, Option<TypeId>> {
        let names = self.callee_class_type_param_names(call.function);
        let HirOrigin::ClassConstructor { class, .. } = call.function.origin else {
            return HashMap::new();
        };
        match call.dest.and_then(|dest| self.mir.types.get(dest)) {
            Some(Type::Class { name, args }) if *name == class && args.len() == names.len() => {
                let spelled = self.current_function_type_params();
                names
                    .into_iter()
                    .zip(args)
                    .map(|(param, arg)| {
                        let erased = match self.mir.types.get(*arg) {
                            Some(Type::TypeParam { name: held }) => !spelled.contains(held),
                            _ => {
                                crate::generic_bindings::actual_type_is_erased(self.mir, *arg, self)
                            }
                        };
                        (param, (!erased).then_some(*arg))
                    })
                    .collect()
            }
            _ => self
                .stated_type_arguments(call)
                .into_iter()
                .map(|(name, ty)| (name, Some(ty)))
                .collect(),
        }
    }

    /// The type an omitted argument of `call` is missing at: the parameter's
    /// `declared` type with the type parameters the call decides replaced.
    ///
    /// `new Box<number>()` omits a `v?: T` that is a `v?: number` there. The
    /// caller has no `T`, so the declared type would spell it erased.
    pub(super) fn omitted_argument_type(
        &self,
        call: StaticCall<'_>,
        pinned: Option<&CallMonomorphization>,
        declared: TypeId,
    ) -> Result<TypeId, EmitError> {
        let own = self.own_generic_target(declared, pinned);
        let bindings = match call.function.origin {
            HirOrigin::ClassConstructor { .. } => {
                let instance = self.built_instance(call);
                let mut bindings = CalleeTypeParamBindings::all_erased(instance.keys().copied());
                for (name, bound) in instance {
                    if let Some(ty) = bound {
                        bindings.state(name, ty);
                    }
                }
                bindings
            }
            HirOrigin::ClassMethod { .. } => {
                return match call.args.first() {
                    Some(receiver) => self.at_receiver(call.function, receiver, own),
                    None => Ok(own),
                };
            }
            HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => return Ok(own),
        };
        Ok(
            crate::generic_bindings::substituted_type_id_interning(self.mir, own, &bindings)
                .unwrap_or(own),
        )
    }

    /// `ty`, of the signature of `method`, with its class's type parameters read
    /// at the type of `receiver`.
    fn at_receiver(
        &self,
        method: &MirFunction,
        receiver: &Operand,
        ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        let Some(instance) = self.declaring_class_instantiation(method, self.operand_ty(receiver)?)
        else {
            return Ok(ty);
        };
        let names = self.callee_class_type_param_names(method);
        let bindings = bind_class_type_params(self.mir, &names, instance, self);
        Ok(
            crate::generic_bindings::substituted_type_id_interning(self.mir, ty, &bindings)
                .unwrap_or(ty),
        )
    }

    /// How `arg` crosses to a constructor parameter that is one of the class's
    /// type parameters, or a value type around one, in a call that builds
    /// `instance`. `None` where the instance does not decide it, or where the
    /// argument is an object the conversion would copy.
    fn built_argument_kind(
        &self,
        arg: &Operand,
        target_ty: TypeId,
        instance: &HashMap<Symbol, Option<TypeId>>,
    ) -> Result<Option<StaticArgumentKind>, EmitError> {
        let source_ty = self.operand_ty(arg)?;
        if let Some(Type::TypeParam { name }) = self.mir.types.get(target_ty)
            && matches!(instance.get(name), Some(None))
        {
            return Ok(Some(StaticArgumentKind::Erased));
        }
        let mut bindings = CalleeTypeParamBindings::all_erased(instance.keys().copied());
        for (name, bound) in instance {
            if let Some(ty) = bound {
                bindings.state(*name, *ty);
            }
        }
        // A list of a parameter the instance holds erased is a list of erased
        // values there, whatever the argument holds.
        let holds_erased = instance
            .iter()
            .any(|(name, bound)| bound.is_none() && type_param_occurs(self.mir, target_ty, *name));
        let is_adapted = matches!(
            self.mir
                .types
                .get(peel_optional(&self.mir.types, target_ty).0),
            Some(Type::Function(_) | Type::Union(_))
        );
        if holds_erased && !is_adapted {
            let carrier = self.mir.types.intern_late(Type::Unknown);
            let stored = bindings.erased_pinned_to(carrier);
            return Ok(crate::generic_bindings::substituted_type_id_interning(
                self.mir, target_ty, &stored,
            )
            .map(StaticArgumentKind::AtType));
        }
        // The arm of the enum the instance has for the class's union.
        if instance.values().all(Option::is_some)
            && self.is_generic_union(target_ty)
            && self.type_mentions_any(target_ty, &instance.keys().copied().collect())
            && self.enters_generic_union(target_ty, source_ty, &bindings)
        {
            return Ok(Some(StaticArgumentKind::GenericUnion {
                declared_ty: target_ty,
                bindings: Some(bindings),
            }));
        }
        let bound_ty =
            crate::generic_bindings::substituted_type_id_interning(self.mir, target_ty, &bindings);
        Ok(bound_ty
            .filter(|ty| {
                *ty != target_ty
                    && *ty != source_ty
                    && (self.is_int32_argument(source_ty, *ty)
                        || crate::generic_bindings::injects(
                            self.mir,
                            self.function.language,
                            source_ty,
                            *ty,
                        ))
            })
            .map(StaticArgumentKind::AtType))
    }

    /// Whether a number is handed to a parameter that is an `int32`, or an
    /// optional one, in the instance built (`new Box<int32>(4)`): it is converted
    /// there, as an argument of a method of that instance is.
    fn is_int32_argument(&self, source_ty: TypeId, target_ty: TypeId) -> bool {
        let slot = peel_optional(&self.mir.types, target_ty).0;
        matches!(self.mir.types.get(source_ty), Some(Type::Float | Type::Int))
            && matches!(self.mir.types.get(slot), Some(Type::FixedInt(_)))
    }

    /// How the argument for `function`'s parameter `index` crosses, in a call
    /// of a static method that pins `pinned`.
    pub(super) fn static_method_argument_kind(
        &self,
        call: StaticCall<'_>,
        index: usize,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<StaticArgumentKind, EmitError> {
        let StaticCall { function, args, .. } = call;
        let (Some(param), Some(arg)) = (function.params.get(index).copied(), args.get(index))
        else {
            return Ok(StaticArgumentKind::AsIs);
        };
        let declared_ty = self.function_local_decl(function, param)?.ty;
        if let Some(pin) = pinned
            && self.enters_generic_union(declared_ty, self.operand_ty(arg)?, &pin.bindings)
        {
            return Ok(StaticArgumentKind::GenericUnion {
                declared_ty,
                bindings: None,
            });
        }
        let target_ty = self.own_generic_target(declared_ty, pinned);
        if self.parameter_needs_mutable_reference_in(function, param) {
            return Ok(StaticArgumentKind::MutableReference {
                substituted_target_ty: target_ty,
                caller_side: target_ty != declared_ty,
            });
        }
        if self.member_borrows_callback(function, param, target_ty) {
            // As for a method: at the declared type, whose by-reference
            // parameters are the callee's ABI, under the call's bindings.
            return Ok(StaticArgumentKind::BorrowedCallback {
                target_ty: if pinned.is_some() {
                    declared_ty
                } else {
                    target_ty
                },
                under_bindings: pinned.is_some(),
            });
        }
        if let Some(pin) = pinned
            && let Some(instantiated_ty) = self.instantiated_callback_slot(
                declared_ty,
                &self.callee_emitted_type_params(function),
                &pin.bindings,
            )
        {
            return Ok(StaticArgumentKind::HeldCallbacks {
                declared_ty,
                instantiated_ty,
                bindings: pin.bindings.clone(),
            });
        }
        Ok(StaticArgumentKind::AtType(target_ty))
    }

    /// Whether a member emits `param`, at `target_ty`, as a borrowed callback
    /// (`&dyn Fn(..)`), the same ABI a free function gets.
    pub(super) fn member_borrows_callback(
        &self,
        function: &MirFunction,
        param: LocalId,
        target_ty: TypeId,
    ) -> bool {
        matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
            && !self
                .function_parameter_requires_owned_in(function, param)
                .unwrap_or(true)
    }

    /// How the argument for `function`'s parameter `index` crosses, in a
    /// method call on `receiver` that pins `pinned`.
    pub(super) fn method_argument_kind(
        &self,
        function: &MirFunction,
        receiver: &Operand,
        index: usize,
        arg: &Operand,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<StaticArgumentKind, EmitError> {
        let Some(param) = function.params.get(index).copied() else {
            return Ok(StaticArgumentKind::AsIs);
        };
        let declared_ty = self.function_local_decl(function, param)?.ty;
        if let Some(call) = pinned
            && self.enters_generic_union(declared_ty, self.operand_ty(arg)?, &call.bindings)
        {
            return Ok(StaticArgumentKind::GenericUnion {
                declared_ty,
                bindings: None,
            });
        }
        let target_ty = self.own_generic_target(declared_ty, pinned);
        // A method's parameters carry the SAME ABI as every other callee's. A
        // parameter the callee mutates in place is emitted `&mut T`
        // (`parameter_needs_mutable_reference_in`, the very predicate that
        // decided the signature), so the argument is a mutable borrow, of the
        // type this call's own and its receiver's type arguments give it.
        if self.parameter_needs_mutable_reference_in(function, param) {
            let passed_ty = self.at_receiver(function, receiver, target_ty)?;
            return Ok(StaticArgumentKind::MutableReference {
                substituted_target_ty: passed_ty,
                caller_side: passed_ty != declared_ty,
            });
        }
        if let Some(held) = self.held_callbacks_kind(function, receiver, declared_ty, pinned)? {
            return Ok(held);
        }
        if target_ty != declared_ty
            && !matches!(self.mir.types.get(target_ty), Some(Type::Function(_)))
        {
            return Ok(StaticArgumentKind::AtType(target_ty));
        }
        let class_type_params = self.callee_class_type_params(function);
        if self.member_borrows_callback(function, param, target_ty) {
            if let Some(kind) =
                self.member_callback_kind(function, receiver, declared_ty, pinned)?
            {
                return Ok(kind);
            }
            // A monomorphized call renders the callback as a free function's:
            // at the DECLARED type (whose by-reference parameters,
            // `&dyn Fn(&T)`, are the callee's ABI) under the call's bindings.
            return Ok(if pinned.is_some() {
                StaticArgumentKind::BorrowedCallback {
                    target_ty: declared_ty,
                    under_bindings: true,
                }
            } else {
                StaticArgumentKind::BorrowedCallback {
                    target_ty: self.method_argument_substituted_target(
                        arg,
                        target_ty,
                        &class_type_params,
                    )?,
                    under_bindings: false,
                }
            });
        }
        let source_ty = self.operand_ty(arg)?;
        // What a callback borrows is written in its declaration alone.
        let slot_ty = if matches!(self.mir.types.get(declared_ty), Some(Type::Function(_)))
            && self.type_mentions_any(declared_ty, &class_type_params)
        {
            declared_ty
        } else {
            target_ty
        };
        match self.receiver_bound_class_param_kind(
            function,
            receiver,
            (source_ty, slot_ty),
            pinned,
        )? {
            Some(kind) => Ok(kind),
            None => self.class_argument_kind(arg, slot_ty, &class_type_params),
        }
    }

    /// How the callbacks behind an absence or in a list cross to a method's
    /// parameter declared as `declared_ty` (`map<U>(read?: (item: T) => U)`):
    /// at the receiver's type arguments and the call's own, each callback with
    /// the parameters its declaration borrows. `None` for a parameter that holds
    /// none, or whose type parameters the call does not all decide.
    fn held_callbacks_kind(
        &self,
        function: &MirFunction,
        receiver: &Operand,
        declared_ty: TypeId,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Option<StaticArgumentKind>, EmitError> {
        let held_ty = crate::generic_lifting::held_type(self.mir, declared_ty);
        let ordered = self.callee_class_type_param_names(function);
        let own = function.type_params.iter().map(|param| param.name);
        let spelled: HashSet<Symbol> = ordered.iter().copied().chain(own).collect();
        if held_ty == declared_ty
            || !matches!(self.mir.types.get(held_ty), Some(Type::Function(_)))
            || !self.type_mentions_any(declared_ty, &spelled)
        {
            return Ok(None);
        }
        let Some(instance) =
            self.declaring_class_instantiation(function, self.operand_ty(receiver)?)
        else {
            return Ok(None);
        };
        let at_instance = bind_class_type_params(self.mir, &ordered, instance, self);
        let known = if at_instance.all_concrete() {
            Some(at_instance)
        } else {
            self.at_the_callers_generics(&ordered, instance, at_instance)
        };
        let Some(mut bindings) = known else {
            return Ok(None);
        };
        bind_own_params(&mut bindings, function, &ordered, pinned);
        // One the call does not pin is the erased value in the type as well.
        for param in &function.type_params {
            if !matches!(
                bindings.get(param.name),
                Some(TypeParamBinding::Concrete(_))
            ) {
                bindings.state(param.name, self.type_id(Type::Unknown)?);
            }
        }
        Ok(
            crate::generic_bindings::substituted_type_id_interning(
                self.mir,
                declared_ty,
                &bindings,
            )
            .map(|instantiated_ty| StaticArgumentKind::HeldCallbacks {
                declared_ty,
                instantiated_ty,
                bindings,
            }),
        )
    }

    /// How a borrowed callback crosses to a parameter, declared as
    /// `declared_ty`, that spells type parameters of the method's class.
    ///
    /// The callback is the one the emitted signature takes, at the receiver's
    /// type arguments: `find(f: (x: T) => boolean)` takes `&dyn Fn(&T)`, so
    /// `Fn(&f64)` on a `Stack<f64>`. A subclass runs the copy of a method it
    /// inherits, which spells the type its base is extended at: `Fn(JsString)`
    /// where `Sub extends Stack<string>`. `None` for a parameter that spells
    /// no type parameter of the class, or a receiver that is no instance.
    fn member_callback_kind(
        &self,
        function: &MirFunction,
        receiver: &Operand,
        declared_ty: TypeId,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Option<StaticArgumentKind>, EmitError> {
        let class_params = self.callee_class_type_params(function);
        if !self.type_mentions_any(declared_ty, &class_params) {
            return Ok(None);
        }
        let receiver_ty = self.operand_ty(receiver)?;
        let (
            HirOrigin::ClassMethod {
                class: declaring, ..
            },
            Some(Type::Class { name, .. }),
        ) = (function.origin, self.mir.types.get(receiver_ty))
        else {
            return Ok(None);
        };
        let Some(class) = crate::classes::find_class(self.mir, *name) else {
            return Ok(None);
        };
        let target_ty = if *name == declaring {
            declared_ty
        } else {
            crate::generic_bindings::substitute_existing_type(
                self.mir,
                declared_ty,
                &crate::classes::inherited_type_substitution(self.mir, *name, declaring),
            )
        };
        let names = class
            .type_params
            .iter()
            .map(|param| param.name)
            .collect::<Vec<_>>();
        let known = crate::generic_bindings::bind_class_type_params_in_scope(
            self.mir,
            &names,
            receiver_ty,
            &self.current_function_type_params(),
            self,
        );
        // `s.set(step)` on a `Store<T[]>` of the caller's own `T`.
        let mut bindings = if known.all_concrete() {
            known
        } else {
            self.at_the_callers_generics(&names, receiver_ty, known.clone())
                .unwrap_or(known)
        };
        bind_own_params(&mut bindings, function, &names, pinned);
        Ok(Some(StaticArgumentKind::MemberCallback {
            target_ty,
            bindings,
        }))
    }

    /// Resolve a method parameter type against the argument's own type when it
    /// mentions the callee class's type parameters.
    ///
    /// The declared parameter of `class Bag<T> { each(cb: (x: T) => void) }` is
    /// spelled with the class's `T`, which the calling function has no binding
    /// for. The argument's type is the evidence Rust's inference uses, so the
    /// class parameters are bound from the declared/actual pair (the same rule
    /// as [`Self::class_argument_kind`]) and the substituted type is
    /// returned. With no class type parameters, nothing bound, or no interned
    /// substitution, the declared type is returned unchanged.
    fn method_argument_substituted_target(
        &self,
        arg: &Operand,
        target_ty: TypeId,
        class_type_params: &HashSet<Symbol>,
    ) -> Result<TypeId, EmitError> {
        if class_type_params.is_empty() {
            return Ok(target_ty);
        }
        let declared_names = class_type_params.iter().copied().collect::<Vec<_>>();
        let bindings = collect_bindings_from_types(
            self.mir,
            &declared_names,
            &[target_ty],
            &[Some(self.operand_ty(arg)?)],
        );
        Ok(substituted_type_id(self.mir, target_ty, &bindings).unwrap_or(target_ty))
    }

    /// The type arguments the receiver of a method of a generic class gives the
    /// class's parameters. `None` for another function, for a return that names
    /// none of them, and where the receiver does not pin each one concretely.
    pub(super) fn receiver_class_bindings(
        &self,
        function: &MirFunction,
        receiver: &Operand,
    ) -> Result<Option<CalleeTypeParamBindings>, EmitError> {
        let class_params = self.callee_class_type_params(function);
        if !matches!(function.origin, HirOrigin::ClassMethod { .. })
            || class_params.is_empty()
            || !self.type_mentions_any(function.return_ty, &class_params)
        {
            return Ok(None);
        }
        let ordered = self.callee_class_type_param_names(function);
        let Some(receiver_ty) =
            self.declaring_class_instantiation(function, self.operand_ty(receiver)?)
        else {
            return Ok(None);
        };
        let bindings = crate::generic_bindings::bind_class_type_params_in_scope(
            self.mir,
            &ordered,
            receiver_ty,
            &self.current_function_type_params(),
            self,
        );
        if bindings.all_concrete() {
            return Ok(Some(bindings));
        }
        Ok(self.as_the_receiver_was_built(&ordered, receiver_ty))
    }

    /// Return a generic class method's return type with the receiver's class
    /// arguments substituted in, when this call really instantiates them.
    ///
    /// `None` — meaning "keep the ordinary erased path" — when the callee is not
    /// a method of a generic class, when its return mentions no class type
    /// parameter (there is nothing to substitute, and the emitted signature is
    /// already the answer), when the receiver does not pin every class type
    /// parameter concretely, or when the substituted type is not interned.
    fn class_method_substituted_return_ty(
        &self,
        function: &MirFunction,
        args: &[Operand],
    ) -> Result<Option<TypeId>, EmitError> {
        if !matches!(function.origin, HirOrigin::ClassMethod { .. }) {
            return Ok(None);
        }
        // The receiver is `args[0]` for every emitted method call; see the
        // `ClassMethod` arm of `rendered_call`, which splits it off first.
        let Some(receiver) = args.first() else {
            return Ok(None);
        };
        // The copy the receiver's class inherits answers that class, a `super`
        // call of it included; a method it declares itself answers what it says.
        if let HirOrigin::ClassMethod { class, method, .. } = function.origin
            && crate::classes::returns_the_receiver_at_its_own_class(self.mir, function)
            && let Some(Type::Class { name, .. }) = self.mir.types.get(self.operand_ty(receiver)?)
            && class != *name
            && (self.context.is_super_call(self.mir, *name, function.id)
                || self
                    .find_class_method_function(*name, method)
                    .is_none_or(|found| found.id == function.id))
        {
            return Ok(Some(self.operand_ty(receiver)?));
        }
        let Some(bindings) = self.receiver_class_bindings(function, receiver)? else {
            return Ok(None);
        };
        let class_params = self.callee_class_type_params(function);
        let own_params = function
            .type_params
            .iter()
            .map(|type_param| type_param.name)
            .filter(|name| !class_params.contains(name))
            .collect::<HashSet<_>>();
        // The receiver says nothing about a parameter of the method's own.
        if self.type_mentions_any(function.return_ty, &own_params) {
            return Ok(substituted_type_id(self.mir, function.return_ty, &bindings));
        }
        // `T | null` at `T = string | undefined` is a type the program may not
        // spell anywhere. A union the bindings change stays as declared, and
        // converts where it sits; what is around it is the receiver's.
        Ok(crate::generic_bindings::substituted_around_unions(
            self.mir,
            function.return_ty,
            &bindings,
            &|ty| {
                matches!(self.mir.types.get(ty), Some(Type::Union(_)))
                    && self.type_mentions_any(ty, &class_params)
            },
        ))
    }

    /// The type `declared` in the signature of the method `function`, with the
    /// arguments `receiver_ty` gives the class's parameters. It stays as
    /// declared where the receiver does not say what each one is.
    pub(super) fn member_type_at_receiver(
        &self,
        function: &MirFunction,
        receiver_ty: TypeId,
        declared: TypeId,
    ) -> TypeId {
        let class_params = self.callee_class_type_params(function);
        if !self.type_mentions_any(declared, &class_params) {
            return declared;
        }
        let Some(instance) = self.declaring_class_instantiation(function, receiver_ty) else {
            return declared;
        };
        let bindings = crate::generic_bindings::bind_class_type_params_in_scope(
            self.mir,
            &self.callee_class_type_param_names(function),
            instance,
            &self.current_function_type_params(),
            self,
        );
        if !bindings.all_concrete() {
            return declared;
        }
        substituted_type_id(self.mir, declared, &bindings).unwrap_or(declared)
    }

    /// The receiver of a class method call, seen as an instance of the
    /// method's DECLARING class.
    ///
    /// A subclass receiver calls the copy of a base method emitted into its own
    /// `impl` (`crate::classes::substituted_inherited_member`), where the
    /// base's parameters are the subclass's arguments: `YearParser extends
    /// Parser<number>` calls `run` at `Parser<f64>`, and `Leaf extends
    /// Middle<string>`, `Middle<T> extends Base<T[]>` calls `Base`'s methods at
    /// `Base<string[]>` (binding the receiver's own arguments positionally
    /// would have given `T = string`). A copy returning its receiver returns
    /// `Self`, i.e. the receiver's own type. `None` when a composed type is not
    /// interned.
    pub(super) fn declaring_class_instantiation(
        &self,
        function: &MirFunction,
        receiver_ty: TypeId,
    ) -> Option<TypeId> {
        let HirOrigin::ClassMethod {
            class: declaring, ..
        } = function.origin
        else {
            return Some(receiver_ty);
        };
        let Some(Type::Class { name, args }) = self.mir.types.get(receiver_ty) else {
            return Some(receiver_ty);
        };
        if *name == declaring {
            return Some(receiver_ty);
        }
        let inherited = crate::classes::inherited_type_substitution(self.mir, *name, declaring);
        let receiver_class = crate::classes::find_class(self.mir, *name)?;
        let receiver_args: HashMap<Symbol, TypeId> = receiver_class
            .type_params
            .iter()
            .map(|param| param.name)
            .zip(args.iter().copied())
            .collect();
        let declaring_class = crate::classes::find_class(self.mir, declaring)?;
        let declaring_args = declaring_class
            .type_params
            .iter()
            .map(|param| {
                let in_receiver_scope = inherited.get(&param.name).copied()?;
                Some(crate::generic_bindings::substitute_existing_type(
                    self.mir,
                    in_receiver_scope,
                    &receiver_args,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        self.mir.types.lookup(&Type::Class {
            name: declaring,
            args: declaring_args,
        })
    }

    /// The `::<..>` a call names its callee's generics with, when rustc cannot
    /// infer them all from the arguments ([`Self::named_type_params`]). Every
    /// other generic stays `_`. Empty for any other call.
    pub(super) fn call_turbofish(
        &self,
        call: StaticCall<'_>,
        monomorphization: Option<&CallMonomorphization>,
    ) -> Result<String, EmitError> {
        let function = call.function;
        let given = self.given_types(call, monomorphization)?;
        let absences = self.absence_arguments(function, &given)?;
        let liftable = self.context.lifted_type_params(function.id);
        let named = self.params_named_at(function, call.args.len())?;
        if absences.is_empty() && !named.iter().any(|name| liftable.contains(name)) {
            return Ok(String::new());
        }
        self.turbofish(function, &named, &given, absences)
    }

    /// Whether [`Self::call_turbofish`] names one of them with the erased
    /// carrier: `maybe()` gives the `T` of `maybe<T>(cb?: (value: T) => boolean)`
    /// no type but `unknown`.
    pub(super) fn names_the_carrier(
        &self,
        call: StaticCall<'_>,
        monomorphization: Option<&CallMonomorphization>,
    ) -> Result<bool, EmitError> {
        let given = self.given_types(call, monomorphization)?;
        let liftable = self.context.lifted_type_params(call.function.id);
        let named = self.params_named_at(call.function, call.args.len())?;
        for (param, ty) in call.function.type_params.iter().zip(given) {
            if liftable.contains(&param.name)
                && named.contains(&param.name)
                && ty.map_or(Ok(true), |stated| {
                    self.rendered_type(stated).map(|text| text.holds_carrier())
                })?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The type arguments of a call that enters `function`, given `given` for
    /// each type parameter in declaration order: `_` for one the arguments
    /// decide, the type itself for one of `named`, then `absences`.
    pub(super) fn turbofish(
        &self,
        function: &MirFunction,
        named: &[Symbol],
        given: &[Option<TypeId>],
        absences: Vec<String>,
    ) -> Result<String, EmitError> {
        let liftable = self.context.lifted_type_params(function.id);
        let mut parts = Vec::new();
        for (index, type_param) in function.type_params.iter().enumerate() {
            if !liftable.contains(&type_param.name) {
                continue;
            }
            parts.push(if named.contains(&type_param.name) {
                match given.get(index) {
                    Some(Some(ty)) => self.rendered_type(*ty)?.into_string(),
                    _ => "SmeltUnknown".to_owned(),
                }
            } else {
                "_".to_owned()
            });
        }
        parts.extend(
            self.context
                .callback_generic_params(self.mir, function)?
                .into_iter()
                .map(|_| "_".to_owned()),
        );
        parts.extend(absences);
        Ok(format!("::<{}>", parts.join(", ")))
    }

    /// The type the emitted call `function(args)` evaluates to, for a call that
    /// pins `pinned` on its callee; `None` for a constructor, which builds the
    /// type its destination names.
    pub(super) fn decide_call_result(
        &self,
        call: StaticCall<'_>,
        pinned: Option<&CallMonomorphization>,
    ) -> Result<Option<TypeId>, EmitError> {
        let StaticCall { function, args, .. } = call;
        if matches!(function.origin, HirOrigin::ClassConstructor { .. }) {
            return Ok(None);
        }
        // A method of a generic class whose declared return mentions
        // a class type parameter (`get(): T`, `all(): T[]`) returns
        // the receiver's concrete instantiation at this call site:
        // `Box<f64>::all` really evaluates to `SmeltList<f64>`. The
        // receiver pins the class arguments, so the substituted
        // return is the honest source type and no `SmeltUnknown`
        // extraction is emitted against an already-concrete value.
        if let Some(method_return) = self.class_method_substituted_return_ty(function, args)? {
            return Ok(Some(method_return));
        }
        // A generic free function monomorphized at this call site
        // (`identity<T>(x: T): T`, `at<T>(xs: T[], ..): T[]`) really
        // evaluates to its declared return with the call site's bindings
        // applied. A return that spells none of the callee's parameters is
        // already stated by the emitted signature.
        let own_params = self.callee_free_function_type_params(function);
        let returned = pinned
            .filter(|_| self.type_mentions_any(function.return_ty, &own_params))
            .map(|instance| instance.return_ty);
        if function.is_async && !function.is_generator {
            let settled = returned.unwrap_or(function.return_ty);
            return self.type_id(Type::Future(settled)).map(Some);
        }
        if returned.is_some() {
            return Ok(returned);
        }
        let emitted = self
            .emitted_function_return_type(&self.emitted_signature_key(function)?)
            .unwrap_or(function.return_ty);
        self.at_erased_own_params(function, emitted).map(Some)
    }

    /// `ty`, which the signature of `function` declares, where this caller has a
    /// type parameter in scope of the same name as one `function` erases: that
    /// one is the erased value, and the caller's is not (`probe<T>` that calls an
    /// erased `identity<T>`).
    fn at_erased_own_params(
        &self,
        function: &MirFunction,
        ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        let emitted = self.callee_emitted_type_params(function);
        let unknown = self.type_id(Type::Unknown)?;
        let in_scope = self.current_function_type_params();
        let mut mentioned = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, ty, &mut mentioned);
        let erased = mentioned
            .into_iter()
            .filter(|name| in_scope.contains(name) && !emitted.contains(name))
            .map(|name| (name, unknown));
        let at = crate::generic_bindings::CalleeTypeParamBindings::stated(erased);
        Ok(crate::generic_bindings::substituted_type_id_interning(self.mir, ty, &at).unwrap_or(ty))
    }

    /// Whether `ty` is a union with a type-parameter arm that the callee
    /// spells as its own generic enum (`crate::emitter::union`), which a call
    /// site receives at its bindings and converts arm by arm.
    pub(super) fn is_generic_union(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Union(_)))
            && self.concrete_union_members(ty).is_some()
    }

    /// Whether a call returning `returned` hands over a generic union of the
    /// callee ([`Self::is_generic_union`]), bare or inside a container.
    pub(super) fn returns_generic_union(&self, returned: TypeId) -> bool {
        self.is_generic_union(returned)
            || self.mir.types.get(returned).is_some_and(|kind| {
                crate::generic_bindings::converts_element_by_element(kind)
                    && kind
                        .children()
                        .any(|child| self.returns_generic_union(child))
            })
    }

    /// The monomorphization decision for a static callee, for seam checking.
    ///
    /// Debug-only. Returns `None` for a non-static callee and for any failure:
    /// a check may not change emission, including by failing differently from
    /// the emission path it observes.
    #[cfg(debug_assertions)]
    pub(super) fn sampled_call_monomorphization(
        &self,
        callee: &Callee,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Option<CallMonomorphization> {
        let call = self.static_call_of(callee, args, Some(dest_ty)).ok()??;
        self.call_monomorphization(call).ok()?
    }

    /// A callee's Rust name for a seam-assertion message.
    #[cfg(debug_assertions)]
    pub(super) fn sampled_callee_name(&self, callee: &Callee) -> String {
        let Callee::Static(func, _) = callee else {
            return "<indirect callee>".to_owned();
        };
        id_index(func.0, "function index does not fit usize")
            .ok()
            .and_then(|index| self.mir.functions.get(index))
            .and_then(|function| self.function_rust_name(function).ok())
            .unwrap_or_else(|| "<unnameable callee>".to_owned())
    }
}

/// The concrete instantiation one static call site pins on a generic callee.
///
/// Produced by [`FunctionEmitter::decide_call_monomorphization`] and consumed by
/// both halves of the same call: the argument rendering and the type the call
/// expression is claimed to produce. Sharing one decision between them is what
/// keeps the two sides from disagreeing — a monomorphized argument with an
/// erased return claim (or the reverse) is exactly the E0308 this analysis
/// exists to prevent.
// `Debug`/`Eq` exist only for the debug-only seam assertion that compares the
// argument half of a call site against its return half; a release build derives
// nothing, exactly as before the assertions landed.
#[cfg_attr(debug_assertions, derive(Debug, Eq, PartialEq))]
#[derive(Clone)]
pub(super) struct CallMonomorphization {
    /// Every declared type parameter of the callee, pinned to a concrete type.
    pub(super) bindings: CalleeTypeParamBindings,
    /// The callee's declared return type with `bindings` applied.
    ///
    /// This is the type the emitted Rust call really evaluates to, which is not
    /// in general the destination local's type: the frontend's destination
    /// carries the type *after* the surrounding conversion (`last<T>(xs): T |
    /// undefined` called on a `number[][]` produces `Option<SmeltList<f64>>`
    /// into a `SmeltList<f64>` destination).
    pub(super) return_ty: TypeId,
}

impl CallMonomorphization {
    /// The type `pinned` gives each type parameter of `function`, in
    /// declaration order.
    pub(super) fn given(pinned: Option<&Self>, function: &MirFunction) -> Vec<Option<TypeId>> {
        function
            .type_params
            .iter()
            .map(
                |param| match pinned.and_then(|call| call.bindings.get(param.name)) {
                    Some(TypeParamBinding::Concrete(ty)) => Some(ty),
                    _ => None,
                },
            )
            .collect()
    }
}

/// The call [`FunctionEmitter::pin_call`] instantiates.
struct PinnedSite<'call> {
    /// The callee.
    function: &'call MirFunction,
    /// The callee's own type parameters.
    own_params: &'call HashSet<Symbol>,
    /// The type of each parameter in the callee's emitted signature.
    declared: &'call [TypeId],
    /// The type of the argument at each parameter; `None` for one omitted.
    actual: &'call [Option<TypeId>],
}

/// Bind in `bindings`, which hold what the class of `method` is given for
/// `class_params`, the type parameters the method declares itself: at what the
/// call pinned, or erased.
fn bind_own_params(
    bindings: &mut CalleeTypeParamBindings,
    method: &MirFunction,
    class_params: &[Symbol],
    pinned: Option<&CallMonomorphization>,
) {
    let own = method.type_params.iter().map(|param| param.name);
    bindings.declare_erased(own.clone());
    for param in own.filter(|param| !class_params.contains(param)) {
        if let Some(TypeParamBinding::Concrete(bound)) =
            pinned.and_then(|call| call.bindings.get(param))
        {
            bindings.state(param, bound);
        }
    }
}

/// Whether both types are functions and the actual callback returns what the
/// slot does under `bindings`, as far as the slot's return spells a type
/// parameter.
fn callback_return_fits(
    mir: &Mir,
    declared: TypeId,
    actual: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    let (Some(Type::Function(declared)), Some(Type::Function(actual))) =
        (mir.types.get(declared), mir.types.get(actual))
    else {
        return false;
    };
    substitution_matches(mir, declared.return_ty, actual.return_ty, bindings)
        || crate::generic_bindings::adapted_return_matches_where_bound(
            mir,
            declared.return_ty,
            actual.return_ty,
            bindings,
        )
}

/// Whether every type parameter `callback_ty` mentions is pinned at this call
/// site by some NON-callback position whose declared type matches its argument
/// exactly under `bindings` (see `decide_call_monomorphization`, check 5).
fn type_params_pinned_by_values(
    mir: &Mir,
    declared: &[TypeId],
    actual: &[Option<TypeId>],
    callback_ty: TypeId,
    bindings: &CalleeTypeParamBindings,
) -> bool {
    let mut mentioned = HashSet::new();
    crate::generic_bindings::collect_type_param_occurrences(mir, callback_ty, &mut mentioned);
    mentioned.iter().all(|name| {
        declared.iter().zip(actual).any(|(declared_ty, supplied)| {
            let Some(actual_ty) = supplied else {
                return false;
            };
            !matches!(mir.types.get(*declared_ty), Some(Type::Function(_)))
                && type_param_occurs(mir, *declared_ty, *name)
                && substitution_matches(mir, *declared_ty, *actual_ty, bindings)
        })
    })
}
