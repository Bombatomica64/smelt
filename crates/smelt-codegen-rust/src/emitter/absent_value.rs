//! Typed absent-value adapters: a `T | null` nested in a container keeps its
//! `null` where the container's own runtime impl would answer `undefined`.
//!
//! A source `T | null` and `T | undefined` both store as a Rust `Option<T>`;
//! the type tells them apart (`Type::Optional(T, Absence)`) and the
//! emitter's own conversions read the tag: a top-level erasure answers `null` (`optional_absent_value`), and so does a
//! list copied element by element, because each element goes through
//! [`FunctionEmitter::erase_rendered`] with its own type. What cannot read the
//! tag is a runtime impl chosen by the RUST type: the live erased view of a
//! list, `Map` or `Set` (`SmeltLiveListWith`, `into_live_smelt_unknown`), the
//! snapshot erasure of a `Map`/`Set`, and every `SmeltInspect` container impl.
//! Through those, `Option<f64>` is one type, and its `None` became `undefined`
//! (`console.log(xs)` of a `(number | null)[]` printed `[ 1, undefined ]`).
//!
//! The adapter is the emitter's typed conversion handed to the runtime as a
//! closure: the runtime's container code takes an element erasure
//! (`into_live_smelt_unknown_with`, `into_smelt_unknown_with`) or an element
//! inspector (`smelt_inspect_list_with` and its siblings), and its plain trait
//! impls are those helpers over the element type's own impl. The emitter passes
//! one only where [`FunctionEmitter::own_reading_differs`] says the element type's
//! rendering differs from its Rust storage type's, so every other program emits
//! exactly what it did.
//!
//! Behavioral requirement: a `null` written into a `T | null` position reads
//! back as `null` through every dynamic boundary and prints as `null`, as in
//! Node (`nullable_containers` parity fixture); `undefined` positions are
//! unchanged. Type-preservation requirement: no value changes its Rust type;
//! the element stays `Option<T>` and the container its typed storage.

use super::*;
use crate::console_inspect_prelude::param_inspector_name;
use crate::type_substitution::TypeSubstitution;

/// Unwraps an optional whose target cannot be absent.
pub(in crate::emitter) const PRESENT_AFTER_NARROWING: &str =
    ".expect(\"optional value was absent after narrowing\")";

impl FunctionEmitter<'_> {
    /// The Rust value of the absent value `absence` (a bare `null` or
    /// `undefined` source value) at the type `target`.
    ///
    /// The bare absent types' own units (`JsNull`, `()`), the erased tag, an
    /// optional's `None` when its outer layer is that absent value, and
    /// `Some(..)` of the inner layer's value when only an inner layer admits it
    /// (`null` in a `T | null | undefined` is `Some(None)`, in a
    /// `null | undefined` is `Some(JsNull)`, in an erased payload
    /// `Some(SmeltUnknown::Null)`). Any other target takes its default, which
    /// no valid source program reads.
    pub(super) fn absent_value_at(
        &self,
        target: TypeId,
        absence: smelt_hir::Absence,
    ) -> Result<RustExpr, EmitError> {
        match self.mir.types.get(target) {
            Some(Type::Unknown) => {
                Ok(self.carrier_expr(self.carrier()?, &RustExpr::atom(Self::absent_tag(absence))))
            }
            Some(Type::Union(_)) if self.erased_parameter_arm(target).is_some() => self
                .absence_in_an_arm(target, absence)?
                .ok_or_else(|| EmitError::new("a union lost the arm of its type parameter")),
            _ => match self.absent_payload_at(target, absence)? {
                Some(payload) => Ok(payload),
                None if self.function.language != smelt_hir::Language::Python
                    && self.is_rendered_erased(
                        target,
                        &TypeSubstitution::lexical(&HashSet::new()),
                    ) =>
                {
                    Ok(self
                        .carrier_expr(self.carrier()?, &RustExpr::atom(Self::absent_tag(absence))))
                }
                None => self.default_value(target),
            },
        }
    }

    /// The value a slot of type `target` holds for `absence`, or `None` when no
    /// value of `target` is absent.
    ///
    /// An optional reaches such a slot only where the source proved it present
    /// (a narrowing) or claimed it (an assertion), so its unwrapping has no
    /// other value to give: it fails ([`PRESENT_AFTER_NARROWING`]).
    pub(super) fn held_absence(
        &self,
        target: TypeId,
        absence: smelt_hir::Absence,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let holds = self.is_carrier_payload(target, scope)
            || self.erased_parameter_arm(target).is_some()
            || matches!(
                self.mir.types.get(target),
                Some(Type::Optional(..) | Type::None(_))
            );
        holds
            .then(|| self.absent_value_at(target, absence))
            .transpose()
    }

    /// What an optional of `target` gives a slot of type `target` where it holds nothing,
    /// or `None` where it has to hold a value.
    pub(super) fn absence_unwrapped(
        &self,
        target: TypeId,
        absence: smelt_hir::Absence,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        // One narrowed to the union it holds is present.
        if self.concrete_union_members(target).is_some() {
            return Ok(None);
        }
        self.held_absence(target, absence, scope)
    }

    /// What the type parameter `name`, a generic of the function being emitted,
    /// spells `absence` as. Its instantiation says, through the parameter's
    /// conversion: `None` for an optional, the number hole for an `undefined`
    /// number, `"undefined"` for a string, a thrown `TypeError` for an object.
    pub(super) fn absence_of_type_param(
        &self,
        name: Symbol,
        absence: smelt_hir::Absence,
    ) -> Result<RustExpr, EmitError> {
        let parameter = crate::names::type_param(self.symbol_name(name)?);
        if absence == smelt_hir::Absence::Undefined {
            return Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!("<{parameter} as SmeltFromUnknown>::smelt_undefined()"),
            )));
        }
        Ok(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "<{parameter} as SmeltFromUnknown>::smelt_from_unknown({})",
                Self::absent_tag(absence)
            ),
        )))
    }

    /// Whether the optional `operand` may be absent where the source takes it as
    /// present: no test on the way there proves it is. Where Python takes an
    /// optional as its payload, its checker did.
    pub(super) fn may_be_asserted_absent(&self, operand: &Operand) -> bool {
        use smelt_mir::BodyOwner;
        if self.function.language == smelt_hir::Language::Python {
            return false;
        }
        let Some(owner) = self.list_body.map(BodyOwner::from) else {
            return true;
        };
        match operand.place() {
            Some(Place::Local(local)) => self.context.asserts_optional(self.mir, owner, *local),
            _ => true,
        }
    }

    /// The optional `owned`, of the payload type and absence `optional`,
    /// converted to `target`.
    ///
    /// An absent value becomes what `target` holds for it
    /// ([`Self::held_absence`]). With an erased payload the optional is an
    /// erased value like any other, whose absent tag converts as one.
    pub(super) fn converted_payload(
        &self,
        owned: &RustExpr,
        optional: (TypeId, smelt_hir::Absence),
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (payload, absence) = optional;
        let absent = self.held_absence(target, absence, scope)?;
        if absent.is_none() && matches!(self.mir.types.get(payload), Some(Type::Unknown)) {
            let tag = RustExpr::atom(Self::absent_tag(absence));
            let erased = owned.postfix(format!(
                ".unwrap_or({})",
                self.carrier_expr(self.carrier()?, &tag).delimited()
            ));
            return self.rendered_at_type(&erased, payload, target, scope);
        }
        let present =
            self.rendered_at_type(&RustExpr::bound("smelt_value"), payload, target, scope)?;
        let mapped = present.delimited();
        Ok(match absent {
            Some(absent) => owned.postfix(format!(
                ".map_or({}, |smelt_value| {mapped})",
                absent.delimited()
            )),
            None => owned
                .postfix(format!(".map(|smelt_value| {mapped})"))
                .postfix(PRESENT_AFTER_NARROWING),
        })
    }

    /// The element `smelt_value` of a list of `source` items, copied into a
    /// list of `target` items.
    ///
    /// A `(string | undefined)[]` is the array view of a regex match, which
    /// TypeScript declares as `string[]` (`RegExpMatchArray`), hiding that a
    /// group may not take part in the match. Using it as the `string[]` it is
    /// declared to be claims nothing about its groups, so the copy must not
    /// fail on an unmatched one: it reads `""`, as falsy and as empty as the
    /// `undefined` Node keeps there. Every other element converts as a value
    /// does, and an absent one fails.
    pub(super) fn list_element_at(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let element = RustExpr::bound("smelt_value");
        let types = &self.mir.types;
        let is_group = matches!(types.get(source),
            Some(Type::Optional(group, smelt_hir::Absence::Undefined))
                if *group == target && types.get(*group) == Some(&Type::String));
        if is_group {
            return Ok(element.postfix(".unwrap_or_default()"));
        }
        self.rendered_at_type(&element, source, target, scope)
    }

    /// The argument `owned`, an optional of type `source`, at a parameter of
    /// type `param` a call may omit (`omittable`: its position is at or past
    /// `required_params`), when an absent one means the parameter's default.
    ///
    /// A parameter that may be omitted admits `undefined` in its type, unless
    /// its default is the type's zero value (`= []`, `= ""`, `= {}`): then the
    /// caller passes that value for an omitted argument, and the same one for
    /// an `undefined` it passes on. `None` for every other argument.
    pub(super) fn zero_defaulted_argument(
        &self,
        owned: &RustExpr,
        source: TypeId,
        (param, omittable): (TypeId, bool),
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(&Type::Optional(inner, absence)) = self.mir.types.get(source) else {
            return Ok(None);
        };
        if !omittable || self.held_absence(param, absence, scope)?.is_some() {
            return Ok(None);
        }
        let (payload, ..) = smelt_hir::type_normalize::peel_optional(&self.mir.types, source);
        let present = if payload == inner {
            owned.clone()
        } else {
            owned.postfix(".flatten()")
        };
        let zero = self.default_value(param)?;
        if payload == param {
            // A scalar literal costs nothing to build on the present path.
            let scalar = matches!(
                self.mir.types.get(param),
                Some(Type::Float | Type::Int | Type::PyInt | Type::Bool)
            );
            return Ok(Some(present.postfix(if scalar {
                format!(".unwrap_or({})", zero.delimited())
            } else {
                format!(".unwrap_or_else(|| {})", zero.delimited())
            })));
        }
        let mapped =
            self.rendered_at_type(&RustExpr::path("smelt_value"), payload, param, scope)?;
        Ok(Some(present.postfix(format!(
            ".map_or_else(|| {}, |smelt_value| {})",
            zero.delimited(),
            mapped.delimited()
        ))))
    }

    /// [`Self::zero_defaulted_argument`] of the operand `arg`.
    pub(super) fn zero_defaulted_operand(
        &self,
        arg: &Operand,
        param: (TypeId, bool),
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let source = self.operand_ty(arg)?;
        if !param.1 || !matches!(self.mir.types.get(source), Some(Type::Optional(..))) {
            return Ok(None);
        }
        self.zero_defaulted_argument(&self.operand_expr(arg)?, source, param, scope)
    }

    /// The `Some(..)` an optional `target` holds `absence` as, when only an
    /// inner layer admits it (`null` in a `T | null | undefined` is
    /// `Some(None)`); `None` when `target` is not such an optional, so the
    /// value is the optional's own `None`.
    pub(super) fn absent_payload_at(
        &self,
        target: TypeId,
        absence: smelt_hir::Absence,
    ) -> Result<Option<RustExpr>, EmitError> {
        match self.mir.types.get(target) {
            Some(&Type::Optional(inner, outer))
                if outer != absence && self.admits_absence(inner, absence) =>
            {
                Ok(Some(RustExpr::chain(format!(
                    "Some({})",
                    self.absent_value_at(inner, absence)?.delimited()
                ))))
            }
            _ => Ok(None),
        }
    }

    /// Whether a value of `ty` can be the absent value `absence`: its bare
    /// type, an optional with a layer of it, the erased carrier, or a union with
    /// an erased type parameter in an arm.
    pub(super) fn admits_absence(&self, ty: TypeId, absence: smelt_hir::Absence) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Unknown) => true,
            Some(Type::PyValue) => absence == smelt_hir::Absence::Undefined,
            Some(Type::None(own)) => *own == absence,
            Some(&Type::Optional(inner, outer)) => {
                outer == absence || self.admits_absence(inner, absence)
            }
            Some(Type::Union(_)) => self.erased_parameter_arm(ty).is_some(),
            _ => false,
        }
    }

    /// Whether [`Self::console_inspector`] draws `ty` itself: it holds a
    /// `T | null`, as [`Self::holds_null_absent_in`] has it, or one in a type
    /// argument of a generic record, whose impl cannot see it (a
    /// `Cell<number | null>` stores an `Option<f64>`), or a value of a type
    /// parameter among `params`, whose drawer the caller is handed.
    pub(super) fn needs_inspector(&self, ty: TypeId, params: &[Symbol]) -> bool {
        self.needs_inspector_in(ty, params, 0)
    }

    /// [`Self::needs_inspector`] at `depth`.
    fn needs_inspector_in(&self, ty: TypeId, params: &[Symbol], depth: usize) -> bool {
        self.holds_null_absent_in(ty, depth, &|nominal, depth| {
            if let Some(Type::TypeParam { name }) = self.mir.types.get(nominal) {
                return params.contains(name);
            }
            self.carried_type_args(nominal)
                .into_iter()
                .any(|arg| self.needs_inspector_in(arg, params, depth.saturating_add(1)))
        })
    }

    /// The type arguments of the Rust type of `ty`, in order: those a record's
    /// struct still has ([`crate::generic_elision`]), or those of the generic
    /// enum that stores a union (`Opt<number | null>` is a `SmeltUnionN<T>` at
    /// `T = number | null`).
    pub(super) fn carried_type_args(&self, ty: TypeId) -> Vec<TypeId> {
        match self.mir.types.get(ty) {
            Some(Type::Class { name, args }) => self
                .context
                .type_param_elision()
                .retain_carried(*name, args.clone()),
            Some(Type::Union(_)) => self.union_type_args(ty).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// Whether a value of `ty` holds a `T | null` (a `null`-absent optional)
    /// somewhere a Rust-type-chosen runtime impl would convert or print it:
    /// at the top, or inside an optional, a list, a set, a map, a record or a
    /// tuple. `nominal` answers for a type parameter, a record type and a union,
    /// whose impls are emitted per program and read the tag themselves, except
    /// for what their type arguments hold. Bounded by `depth`, so a cyclic table
    /// terminates.
    pub(super) fn holds_null_absent_in(
        &self,
        ty: TypeId,
        depth: usize,
        nominal: &dyn Fn(TypeId, usize) -> bool,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        if self.mir.types.absent_is_null(ty) {
            return true;
        }
        match self.mir.types.get(ty) {
            Some(
                Type::Optional(item, _) | Type::List(item) | Type::Set(item) | Type::Mapped(item),
            ) => self.holds_null_absent_in(*item, depth.saturating_add(1), nominal),
            Some(Type::JsMap(key, value) | Type::Dict(key, value)) => {
                self.holds_null_absent_in(*key, depth.saturating_add(1), nominal)
                    || self.holds_null_absent_in(*value, depth.saturating_add(1), nominal)
            }
            Some(Type::Tuple(items)) => items
                .iter()
                .any(|item| self.holds_null_absent_in(*item, depth.saturating_add(1), nominal)),
            Some(Type::TypeParam { .. } | Type::Class { .. } | Type::Union(_)) => {
                nominal(ty, depth)
            }
            Some(
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::PyInt
                | Type::Variants(_)
                | Type::String
                | Type::PyStr
                | Type::Symbol
                | Type::PropKey
                | Type::None(_)
                | Type::Never
                | Type::Unknown
                | Type::PyValue
                | Type::IndexedAccess { .. }
                | Type::Function(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. },
            )
            | None => false,
        }
    }

    /// The erasure of one `ty` element named `param`, as a closure for the
    /// runtime's `_with` container erasures, or `None` when the element type's
    /// own `IntoSmeltUnknown` impl already answers right.
    pub(super) fn element_erasure_closure(
        &self,
        ty: TypeId,
        param: &str,
    ) -> Result<Option<String>, EmitError> {
        if !self.own_reading_differs(ty, 0) && !self.holds_bare_function(ty) {
            return Ok(None);
        }
        let erased = self.erase_rendered(&RustExpr::path(param), ty)?;
        Ok(Some(format!("|{param}| {}", erased.delimited())))
    }

    /// Whether a value of `ty` holds a typed callable (`Rc<dyn Fn(..)>`)
    /// outside a type that erases by its own impl (a class, a union enum). A
    /// callable has no `IntoSmeltUnknown`: a `Set` compares it by its `Rc`
    /// (`SmeltKey`), and its erasure is the adapter the emitter writes.
    pub(super) fn holds_bare_function(&self, ty: TypeId) -> bool {
        crate::generic_lifting::holds_bare_function(self.mir, ty)
    }

    /// The adapter-taking form of a container erasure `method`
    /// (`.into_live_smelt_unknown()` or `.into_smelt_unknown()`) over
    /// `elements` (a set's member, or a map's key and value): the method
    /// itself when every element erases by its own impl, else its `_with`
    /// twin handed one erasure per element.
    pub(super) fn container_erasure_with(
        &self,
        method: &str,
        elements: &[TypeId],
    ) -> Result<String, EmitError> {
        // A map's elements are its key and value; a set's one element is a value.
        let params = if elements.len() == 2 {
            ["smelt_key", "smelt_value"].as_slice()
        } else {
            ["smelt_value"].as_slice()
        };
        let closures = elements
            .iter()
            .zip(params)
            .map(|(element, param)| self.element_erasure_closure(*element, param))
            .collect::<Result<Vec<_>, _>>()?;
        if closures.iter().all(Option::is_none) {
            return Ok(method.to_owned());
        }
        let live = method == ".into_live_smelt_unknown()";
        let restores = if live {
            None
        } else {
            self.callback_restores(elements)?
        };
        let arguments = closures
            .into_iter()
            .map(|closure| {
                let erase =
                    closure.unwrap_or_else(|| "IntoSmeltUnknown::into_smelt_unknown".to_owned());
                // The snapshot form borrows its erasures; the live form keeps them.
                if live || restores.is_some() {
                    erase
                } else {
                    format!("&{erase}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(read_back) = restores {
            return Ok(format!(
                ".into_live_smelt_unknown_through({arguments}, {read_back})"
            ));
        }
        let base = method.trim_end_matches("()");
        Ok(format!("{base}_with({arguments})"))
    }

    /// The method that erases a list of functions, each of type `item`, to a live
    /// view of it. `None` for a list of anything else.
    pub(super) fn callback_list_erasure(&self, item: TypeId) -> Result<Option<String>, EmitError> {
        let is_live = crate::runtime_prelude::flag(self.context, "live_arrays") == Some(true);
        if !is_live || !self.holds_bare_function(item) {
            return Ok(None);
        }
        let Some(erase) = self.element_erasure_closure(item, "smelt_value")? else {
            return Ok(None);
        };
        self.context.note_emitted_need(Need::CallbackListViews);
        let restore = self.element_restores(&[item], &self.render_scope())?;
        Ok(Some(format!(
            ".into_live_smelt_unknown_through({erase}, {restore})"
        )))
    }

    /// The closures that read each of a `Set`'s or a `Map`'s `elements` back from
    /// an erased value, when it holds functions (`holds_callbacks`): what the live view of a container stores
    /// where the elements have no `SmeltFromUnknown`. `None` for any other one.
    fn callback_restores(&self, elements: &[TypeId]) -> Result<Option<String>, EmitError> {
        if crate::runtime_prelude::flag(self.context, "live_containers") != Some(true)
            || !elements
                .last()
                .is_some_and(|item| self.holds_bare_function(*item))
        {
            return Ok(None);
        }
        self.element_restores(elements, &self.render_scope())
            .map(Some)
    }

    /// One closure for each of `elements` that reads it back from an erased value.
    pub(super) fn element_restores(
        &self,
        elements: &[TypeId],
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let restores = elements
            .iter()
            .map(|element| {
                let read =
                    self.extract_rendered(&RustExpr::bound("smelt_value"), *element, scope)?;
                Ok(format!("|smelt_value: SmeltUnknown| {}", read.delimited()))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(restores.join(", "))
    }

    /// The erased value `text` as the container of functions that
    /// `function` builds, `elements` the types it holds: each is
    /// converted here, both ways, for the erased container to stay this one.
    pub(super) fn callbacks_from_unknown(
        &self,
        function: &str,
        text: &RustExpr,
        elements: &[TypeId],
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let erasures = elements
            .iter()
            .map(|element| {
                Ok(self
                    .element_erasure_closure(*element, "smelt_value")?
                    .unwrap_or_else(|| "IntoSmeltUnknown::into_smelt_unknown".to_owned()))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        let erase = match erasures.as_slice() {
            [only] => only.clone(),
            several => format!("({})", several.join(", ")),
        };
        let types = elements
            .iter()
            .map(|element| Ok(self.rendered_type(*element)?.to_string()))
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        let restores = self.element_restores(elements, scope)?;
        Ok(RustExpr::chain(format!(
            "{function}::<{types}>(({text}).into_smelt_unknown(), {erase}, {restores})",
            text = text.delimited()
        )))
    }

    /// How a `ty` value is drawn by `console.log`, as a closure taking the value
    /// by reference, the inspect context and the depth, when its Rust storage
    /// type's `SmeltInspect` impl would draw it wrong; `None` when that impl is
    /// right. A `T | null` draws its absent value as `null`; a container whose
    /// elements need an inspector passes one to its `_with` helper.
    ///
    /// The closure's parameters are typed: it is called directly as well as
    /// handed on as a `SmeltInspector`, and a direct call infers nothing
    /// before its body reads a tuple field.
    pub(super) fn console_inspector(&self, ty: TypeId) -> Result<Option<String>, EmitError> {
        self.console_inspector_in(ty, &[])
    }

    /// [`Self::console_inspector`] inside the impl of a generic record or
    /// union (`FunctionEmitter::for_generated_item`), whose type parameters
    /// `params` are drawn by the inspectors [`param_inspector_name`] names.
    pub(super) fn console_inspector_in(
        &self,
        ty: TypeId,
        params: &[Symbol],
    ) -> Result<Option<String>, EmitError> {
        if !self.needs_inspector(ty, params) {
            return Ok(None);
        }
        let inspector_of = |part: TypeId| self.console_inspector_in(part, params);
        let own = || "SmeltInspect::smelt_inspect".to_owned();
        let body = match self.mir.types.get(ty) {
            // A mapped type is stored and rendered as its base.
            Some(&Type::Mapped(base)) => return inspector_of(base),
            Some(&Type::Optional(inner, absence)) => {
                // Each layer draws its own absent value.
                let absent = absence.js_text();
                let present =
                    inspector_of(inner)?.map_or_else(own, |inspector| format!("({inspector})"));
                let nothing = if self.context.demand().has(Need::InspectStyles) {
                    format!("smelt_ctx.absent({absent:?}, smelt_depth)")
                } else {
                    format!("{absent:?}.to_owned()")
                };
                format!(
                    "match smelt_value {{ Some(smelt_value) => {present}(smelt_value, smelt_ctx, smelt_depth), None => {nothing} }}"
                )
            }
            Some(Type::List(item)) => format!(
                "smelt_inspect_list_with(smelt_value, smelt_ctx, smelt_depth, &{})",
                inspector_of(*item)?.unwrap_or_else(own)
            ),
            Some(Type::Set(item)) => {
                let helper = if self.set_container_name(*item) == "SmeltPrimSet" {
                    "smelt_inspect_prim_set_with"
                } else {
                    "smelt_inspect_set_with"
                };
                format!(
                    "{helper}(smelt_value, smelt_ctx, smelt_depth, &{})",
                    inspector_of(*item)?.unwrap_or_else(own)
                )
            }
            Some(Type::JsMap(key, value)) => format!(
                "smelt_inspect_map_with(smelt_value, smelt_ctx, smelt_depth, &{}, &{})",
                inspector_of(*key)?.unwrap_or_else(own),
                inspector_of(*value)?.unwrap_or_else(own)
            ),
            Some(Type::Dict(_, value)) => format!(
                "smelt_inspect_record_with(smelt_value, smelt_ctx, smelt_depth, &{})",
                inspector_of(*value)?.unwrap_or_else(own)
            ),
            Some(Type::Tuple(items)) => {
                let entries = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        Ok(match inspector_of(*item)? {
                            Some(inspector) => format!(
                                "&SmeltInspectWith {{ value: &smelt_value.{index}, inspect: &{inspector} }} as &dyn SmeltInspect"
                            ),
                            None => format!("&smelt_value.{index} as &dyn SmeltInspect"),
                        })
                    })
                    .collect::<Result<Vec<_>, EmitError>>()?
                    .join(", ");
                format!("smelt_inspect_array(smelt_ctx, smelt_depth, None, &[{entries}])")
            }
            Some(Type::TypeParam { name }) => {
                return Ok(params
                    .iter()
                    .position(|param| param == name)
                    .map(param_inspector_name));
            }
            Some(Type::Class { .. } | Type::Union(_)) => {
                let drawn = self
                    .carried_type_args(ty)
                    .into_iter()
                    .map(|arg| Ok(format!(", &{}", inspector_of(arg)?.unwrap_or_else(own))))
                    .collect::<Result<String, EmitError>>()?;
                format!("smelt_value.smelt_inspect_with(smelt_ctx, smelt_depth{drawn})")
            }
            Some(
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::PyInt
                | Type::Variants(_)
                | Type::String
                | Type::PyStr
                | Type::Symbol
                | Type::PropKey
                | Type::None(_)
                | Type::Never
                | Type::Unknown
                | Type::PyValue
                | Type::IndexedAccess { .. }
                | Type::Function(_)
                | Type::Future(_)
                | Type::Generator { .. }
                | Type::GeneratorResult { .. },
            )
            | None => return Ok(None),
        };
        Ok(Some(format!(
            "|smelt_value: &{}, smelt_ctx: &mut SmeltInspectContext, smelt_depth: usize| -> String {{ {body} }}",
            self.rendered_type(ty)?
        )))
    }

    /// The text a top-level `console.log` of `value` (a reference expression of
    /// type `ty`) prints, for a `ty` that [`Self::needs_inspector`].
    ///
    /// A top-level optional prints its absent word or its present value as a
    /// top-level argument (a string raw, as `smelt_console_text` prints it);
    /// anything else is drawn by its inspector from a fresh context at depth 0,
    /// as `smelt_console_text` starts one.
    pub(super) fn console_text_of(&self, ty: TypeId, value: &str) -> Result<String, EmitError> {
        // Each optional layer draws its own absent value; a two-layer
        // `T | null | undefined` draws `undefined` outside and `null` inside.
        if let Some(&Type::Optional(inner, absence)) = self.mir.types.get(ty) {
            return Ok(format!(
                "match {value} {{ Some(smelt_value) => {}, None => {:?}.to_owned() }}",
                self.console_text_of(inner, "smelt_value")?,
                absence.js_text()
            ));
        }
        Ok(match self.console_inspector(ty)? {
            Some(inspector) => format!(
                "{{ let mut smelt_ctx = SmeltInspectContext::default(); ({inspector})({value}, &mut smelt_ctx, 0) }}"
            ),
            None => format!("SmeltInspect::smelt_console_text({value})"),
        })
    }
}
