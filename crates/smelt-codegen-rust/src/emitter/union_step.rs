//! How a value goes into a union that has an enum, or out of one, decided
//! before it is written.
//!
//! A step names arms by their place in the union, the number of their variant.
//! What an arm holds is converted by [`FunctionEmitter::convert`] when it is
//! written.

use super::polymorphic_cast::Downcast;
use super::render_scope::RenderScope;
use super::*;
use crate::rust::RustExpr;
use crate::union_arm_fit::{ArmFit, LiteralTest};
use smelt_hir::{Relation, type_normalize::peel_optional};

/// How a value goes into a union, or a union becomes a value of another type.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum UnionStep {
    /// Into an arm.
    Into(IntoUnion),
    /// Out of the arm it is in.
    OutOf(OutOfUnion),
}

/// How a value goes into a union.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum IntoUnion {
    /// It is of the arm's type.
    Arm(usize),
    /// Converted to the arm's type.
    ConvertedArm(usize),
    /// Erased into an arm whose type parameter is erased here.
    ErasedArm(usize),
    /// A record that fits several arms, routed by the literals and keys it
    /// holds.
    ByDiscriminant,
    /// A value of a type parameter that is a Rust generic, routed by what it
    /// is.
    OfParameter,
    /// An erased value, routed by what it is.
    OfErased,
}

/// How a union becomes a value of another type.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) enum OutOfUnion {
    /// A promise of what `await` answers: the promise in an arm, or one already
    /// resolved with the value.
    Awaited,
    /// A call's union whose arms hold unions or optionals themselves: each is
    /// converted whole.
    Flattened,
    /// Functions called through the one signature their shared parameters give.
    SharedCall,
    /// Arm by arm.
    Arms(ProjectedArms),
}

/// The arms of a union a value of another type is taken out of, in the order
/// they are tried.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::emitter) struct ProjectedArms {
    /// Each way out.
    arms: Vec<ProjectedArm>,
    /// The arms of which some value has no way out: a value of theirs is a
    /// `TypeError`.
    excluded: Vec<usize>,
}

/// One way out of a union.
#[derive(Clone, Debug, PartialEq)]
struct ProjectedArm {
    /// The arm the value is in.
    from: usize,
    /// The type of the value there.
    held: TypeId,
    /// What has to be true of the value.
    test: ArmTest,
    /// The arm of the target it enters; `None` when the target has none, or is
    /// entered by its own rules.
    into: Option<usize>,
    /// How it is converted.
    how: ArmConversion,
}

/// What has to be true of a value for it to take a way out.
#[derive(Clone, Debug, PartialEq)]
enum ArmTest {
    /// Nothing.
    Always,
    /// Its properties hold these literals.
    Literals(Vec<LiteralTest>),
    /// It is an array of this many items.
    Length(usize),
    /// It is an empty array.
    Empty,
    /// It is an instance of this class, below the one of its arm.
    InstanceOf(Symbol),
}

/// How the value of an arm is converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArmConversion {
    /// It is of the wanted type.
    Moved,
    /// As a value of its type is.
    Converted,
    /// By what it is at run time.
    ByTag,
    /// To the one arm of the target that is a class below its own, when it is
    /// an instance of that class.
    Downcast,
    /// Into the target union, as a value of its type outside a union is.
    Injected(IntoUnion),
    /// A new empty array with its identity.
    EmptyArray,
    /// A Python `int` as the double it is stored as in a `float`.
    ToDouble,
    /// A member of an `IntEnum` or a `StrEnum` as the `int` or `str` it also is.
    ToValue,
}

/// An arm of a target union that TypeScript assigns a value to.
struct EnteredArm {
    /// The arm, and what the value has to hold to enter it.
    fit: ArmFit,
    /// Whether the value enters as itself, not as a copy.
    kept: bool,
}

/// Whether every value enters one of `entered`: the last asks nothing of it.
fn every_value_enters(entered: &[EnteredArm]) -> bool {
    entered.last().is_some_and(|arm| arm.fit.tests.is_empty())
}

/// The decision.
impl FunctionEmitter<'_> {
    /// The values that `step`, from `source` to `target`, converts by their own
    /// types; `None` for a step that asks an erased value.
    pub(super) fn arms_moved(
        &self,
        step: &UnionStep,
        source: TypeId,
        target: TypeId,
    ) -> Option<Vec<(TypeId, TypeId)>> {
        let arm = |index: usize| self.concrete_union_members(target)?.get(index).copied();
        let injected = |held: TypeId, into: IntoUnion| match into {
            IntoUnion::Arm(_) => Some(None),
            IntoUnion::ConvertedArm(index) => Some(Some((held, arm(index)?))),
            IntoUnion::ErasedArm(_)
            | IntoUnion::ByDiscriminant
            | IntoUnion::OfParameter
            | IntoUnion::OfErased => None,
        };
        let moved = match step {
            UnionStep::Into(into) => vec![injected(source, *into)?],
            UnionStep::OutOf(OutOfUnion::Arms(projected)) => projected
                .arms
                .iter()
                .map(|way| match way.how {
                    ArmConversion::Moved
                    | ArmConversion::EmptyArray
                    | ArmConversion::ToDouble
                    | ArmConversion::ToValue => Some(None),
                    ArmConversion::Converted => {
                        Some(Some((way.held, way.into.map_or(Some(target), arm)?)))
                    }
                    ArmConversion::Injected(into) => injected(way.held, into),
                    ArmConversion::ByTag | ArmConversion::Downcast => None,
                })
                .collect::<Option<_>>()?,
            UnionStep::OutOf(
                OutOfUnion::Awaited | OutOfUnion::Flattened | OutOfUnion::SharedCall,
            ) => return None,
        };
        Some(moved.into_iter().flatten().collect())
    }

    /// How a value of `source` becomes one of `target` when either is a union
    /// with an enum; `None` when neither is, or when the union has no arm for
    /// it and converts whole.
    ///
    /// # Errors
    /// A type the program does not have.
    pub(super) fn union_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<UnionStep>, EmitError> {
        let into = self.step_into_union(source, target, scope)?;
        // A value of another union with an arm for a string is in that arm when
        // it holds one, not in the one erased for the rest.
        if into.is_none_or(|step| matches!(step, IntoUnion::ErasedArm(_)))
            && let Some(out) = self.out_of_union(source, target, scope)?
        {
            return Ok(Some(UnionStep::OutOf(out)));
        }
        Ok(into.map(UnionStep::Into))
    }

    /// How a value of `source` goes into the union `target`; `None` when it has
    /// no arm for it.
    fn step_into_union(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<IntoUnion>, EmitError> {
        let Some(members) = self.concrete_union_members(target) else {
            return Ok(None);
        };
        if let Some(index) = members.iter().position(|member| *member == source) {
            return Ok(Some(IntoUnion::Arm(index)));
        }
        if let Some(index) = self.arm_by_kind(source, members)? {
            return Ok(Some(IntoUnion::ConvertedArm(index)));
        }
        let shaped = self.arms_of_its_shape(source, members);
        if let [index] = shaped.as_slice() {
            return Ok(Some(IntoUnion::ConvertedArm(*index)));
        }
        // A string-keyed record that fits several object arms (`{ done,
        // hasNext: false }` against `LazyEmpty | LazyNext<T>`, whose literal
        // field types HIR stores as `Bool`) cannot pick its arm statically: the
        // deciding values live in the record. Without a guard that tells the
        // arms apart the choice would be a guess, so it has none.
        if shaped.len() > 1
            && self.is_string_dict(source)
            && shaped
                .iter()
                .filter(|index| {
                    members.get(**index).is_none_or(|member| {
                        self.union_member_structural_guard(*member, members, **index, "value")
                            .is_none()
                    })
                })
                .count()
                <= 1
        {
            return Ok(Some(IntoUnion::ByDiscriminant));
        }
        match self.mir.types.get(source) {
            // A Rust generic is not the carrier: it crosses through the bound
            // every lifted parameter declares. `scope` is the target slot's
            // spelling; the source is read in the function's own.
            Some(Type::TypeParam { name }) if self.current_function_has_type_param(*name) => {
                return Ok(Some(IntoUnion::OfParameter));
            }
            Some(Type::Unknown | Type::TypeParam { .. }) => return Ok(Some(IntoUnion::OfErased)),
            _ => {}
        }
        // A value no arm names, at a generic union whose type parameter is
        // erased here: the value is that `T`. One of this very union is no such
        // value, and would nest the union in its own arm.
        Ok(members
            .iter()
            .position(|member| {
                source != target
                    && match self.mir.types.get(*member) {
                        Some(Type::TypeParam { name }) => !scope.spells(*name),
                        // The parameter where it stands for a function
                        // (`crate::function_arguments`).
                        kind => kind == Some(&Type::Unknown),
                    }
            })
            .map(IntoUnion::ErasedArm))
    }

    /// The one arm of `members` that takes a value of `source` by what it is:
    /// an `async` function, a value of an arm that is a union itself, an
    /// integer, an enum of string literals, or an object that enters as itself.
    fn arm_by_kind(&self, source: TypeId, members: &[TypeId]) -> Result<Option<usize>, EmitError> {
        let types = &self.mir.types;
        let only = |fits: &dyn Fn(TypeId) -> bool| {
            let mut found = members
                .iter()
                .enumerate()
                .filter(|(_, member)| fits(**member))
                .map(|(index, _)| index);
            found.next().filter(|_| found.next().is_none())
        };
        // An `async` function is the function returning its promise: `const
        // slow: Later = async (input) => input` keeps the flag in its type, and
        // the flag does not change the emitted callable.
        if let Some(Type::Function(function)) = types.get(source)
            && function.is_async
            && let Some(index) = only(&|member| {
                matches!(
                    types.get(member),
                    Some(Type::Function(arm)) if !arm.is_async
                        && smelt_hir::FunctionType { is_async: true, ..arm.clone() } == *function
                )
            })
        {
            return Ok(Some(index));
        }
        // `number | ResponseOrInit` where `ResponseOrInit = ResponseInit |
        // Response` keeps the inner union as an enum of its own.
        if let Some(index) = only(&|member| {
            self.concrete_union_members(member)
                .is_some_and(|inner| inner.contains(&source))
        }) {
            return Ok(Some(index));
        }
        // An integer (`Date.now()`, a `length`) is a JavaScript number.
        if matches!(types.get(source), Some(Type::Int | Type::FixedInt(_)))
            && let Some(index) = only(&|member| matches!(types.get(member), Some(Type::Float)))
        {
            return Ok(Some(index));
        }
        // Python's `bool` is an `int`, and either is taken for a `float`.
        if let Some(own @ (Type::Bool | Type::PyInt)) = types.get(source) {
            let whole = only(&|member| types.get(member) == Some(&Type::PyInt));
            let float = || only(&|member| types.get(member) == Some(&Type::Float));
            let is_python = crate::stdlib::is_python(self.mir);
            if let Some(index) = whole
                .or_else(float)
                .filter(|_| is_python || *own != Type::Bool)
            {
                return Ok(Some(index));
            }
        }
        if let Some(index) = members
            .iter()
            .position(|member| self.fits_as_tuple(source, *member))
        {
            return Ok(Some(index));
        }
        // An enum of string literals is a text.
        if matches!(types.get(source), Some(Type::Variants(_)))
            && let Some(index) = only(&|member| types.get(member).is_some_and(Type::is_text))
        {
            return Ok(Some(index));
        }
        // An object of a declared type states its fields and literals, so the
        // arm it enters as itself is the one TypeScript assigns it to.
        if matches!(types.get(source), Some(Type::Class { .. }))
            && let [EnteredArm { fit, kept: true }] = self.entered_arms(source, members)?.as_slice()
            && fit.tests.is_empty()
        {
            return Ok(Some(fit.index));
        }
        Ok(None)
    }

    /// The arms of `members` a value of `source` shares the shape of, differing
    /// in the types of its parts. Where several object arms do, those whose
    /// every required field it has.
    fn arms_of_its_shape(&self, source: TypeId, members: &[TypeId]) -> Vec<usize> {
        let shaped: Vec<(usize, TypeId)> = members
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, member)| self.union_member_shape_matches_source(source, *member))
            .collect();
        let places = |arms: &[(usize, TypeId)]| arms.iter().map(|(index, _)| *index).collect();
        if shaped.len() > 1 {
            let fitted: Vec<(usize, TypeId)> = shaped
                .iter()
                .copied()
                .filter(|(_, member)| self.record_member_accepts_source_fields(source, *member))
                .collect();
            if !fitted.is_empty() {
                return places(&fitted);
            }
        }
        places(&shaped)
    }

    /// Whether `ty` is a dictionary with string keys.
    fn is_string_dict(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Dict(key, _))
            if self.mir.types.get(*key).is_some_and(Type::is_text))
    }

    /// How the union `source` becomes a value of `target`; `None` when no arm
    /// says, so that the union converts whole.
    fn out_of_union(
        &self,
        source: TypeId,
        target: TypeId,
        slot: &RenderScope,
    ) -> Result<Option<OutOfUnion>, EmitError> {
        // What an arm holds is of the emitted function's own scope.
        let scope = &self.render_scope().within(slot);
        if source == target && !self.call_rebinds(source, scope) {
            return Ok(None);
        }
        let Some(members) = self.concrete_union_members(source) else {
            return Ok(None);
        };
        let types = &self.mir.types;
        // Taking the promise arm alone would throw for the value that needs no
        // waiting (Hono's `await this.#dispatch(..)` on `Response |
        // Promise<Response>`).
        if matches!(types.get(target), Some(Type::Future(_)))
            && members
                .iter()
                .any(|member| matches!(types.get(*member), Some(Type::Future(_))))
        {
            return Ok(Some(OutOfUnion::Awaited));
        }
        if self.flattens(members, target, scope) {
            return Ok(Some(OutOfUnion::Flattened));
        }
        if let Some(wanted) = self.concrete_union_members(target) {
            return Ok(self
                .arms_between(source, target, (members, wanted), scope)?
                .map(OutOfUnion::Arms));
        }
        // `Sync | Later` called as `(input: string) => string |
        // Promise<string>`: the frontend's `shared_parameters_call_signature`.
        if let Some(Type::Function(signature)) = types.get(target)
            && members.iter().all(|member| {
                matches!(types.get(*member), Some(Type::Function(arm))
                    if arm.params == signature.params && arm.rest == signature.rest)
            })
        {
            return Ok(Some(OutOfUnion::SharedCall));
        }
        Ok(self.arms_at(target, members, scope)?.map(OutOfUnion::Arms))
    }

    /// Whether the union of `members` answered by a call converts arm by arm,
    /// each at the type the call binds it to.
    ///
    /// `T | int` at `T = int | float` is `int | float`, the two levels
    /// flattened, so that arm holds a value of any arm of `target` and converts
    /// as the union it is. One that is erased is erased by its own type when that
    /// reads otherwise than its Rust type, which is all the callee's enum knows:
    /// `T | number` at `T = (string | null)[]` holds a `null` in an `Option`.
    fn flattens(&self, members: &[TypeId], target: TypeId, scope: &RenderScope) -> bool {
        let types = &self.mir.types;
        let bound_anew = || {
            members.iter().filter_map(|member| {
                let bound = self.call_bound_member(*member, scope);
                (bound != *member).then_some(bound)
            })
        };
        let layered = || {
            bound_anew()
                .any(|bound| matches!(types.get(bound), Some(Type::Union(_) | Type::Optional(..))))
        };
        let misread = || bound_anew().any(|bound| self.has_own_erasure(bound));
        let has_arms = self.concrete_union_members(target).is_some()
            || matches!(types.get(target), Some(Type::Optional(..)));
        let is_erased = !has_arms && self.has_dynamic_shape(target);
        (has_arms && layered() || is_erased && misread())
            && members
                .iter()
                .all(|member| self.call_arm_erased_ty(*member, scope).is_none())
    }

    /// The ways from the arms of the union `source` into those of the union
    /// `target`; `None` when the union erased once and recovered is the same
    /// conversion.
    fn arms_between(
        &self,
        source: TypeId,
        target: TypeId,
        (members, wanted): (&[TypeId], &[TypeId]),
        scope: &RenderScope,
    ) -> Result<Option<ProjectedArms>, EmitError> {
        // One enum stores both unions, at two arguments: a variant stays the
        // variant it is, and what it holds converts.
        let one_enum = self.context.union_instance(self.mir, source).is_some()
            && self.union_name(source) == self.union_name(target);
        let mut projected = ProjectedArms {
            arms: Vec::new(),
            excluded: Vec::new(),
        };
        let mut settled = false;
        let mut fitted = Vec::new();
        for (from, declared) in members.iter().copied().enumerate() {
            let held = self.call_bound_member(declared, scope);
            let mut one = |into, how| {
                projected.arms.push(ProjectedArm {
                    from,
                    held,
                    test: ArmTest::Always,
                    into,
                    how,
                });
            };
            if one_enum && from < wanted.len() {
                one(Some(from), ArmConversion::Converted);
                settled = true;
                continue;
            }
            if let Some(into) = wanted.iter().position(|arm| *arm == held) {
                one(Some(into), ArmConversion::Moved);
                settled = true;
                continue;
            }
            // An arm at a parameter the call erases, or one of a bare type
            // parameter: `T` may be any kind, so no guard excludes it.
            if let Some(erased) = self.arm_read_by_value(declared, scope) {
                projected.arms.push(ProjectedArm {
                    from,
                    held: erased,
                    test: ArmTest::Always,
                    into: None,
                    how: ArmConversion::ByTag,
                });
                settled |= self.call_arm_erased_ty(declared, scope).is_some();
                continue;
            }
            if let Some((into, how)) = self.arm_of_its_class(held, target, wanted)? {
                one(into, how);
                settled = true;
                continue;
            }
            let below = self.arms_below(held, wanted);
            if !below.is_empty() {
                projected
                    .arms
                    .extend(below.into_iter().map(|(into, class)| ProjectedArm {
                        from,
                        held,
                        test: ArmTest::InstanceOf(class),
                        into: Some(into),
                        how: ArmConversion::Converted,
                    }));
                projected.excluded.push(from);
                settled = true;
                continue;
            }
            // A string-keyed RECORD arm (`cond ? { .. } : SKIP_ITEM`) is an
            // object literal the target can still hold: it goes in the way a
            // lone record would.
            if self.is_string_dict(held)
                && let Some(step) = self.step_into_union(held, target, scope)?
            {
                one(None, ArmConversion::Injected(step));
                settled = true;
                continue;
            }
            // An arm of another type that TypeScript assigns to an arm of the
            // target (`{ k: "s"; w: string; note: string }` where the target
            // has a `{ k: "s"; w: string }`).
            let entered = self.entered_arms(held, wanted)?;
            if !entered.is_empty() {
                if !every_value_enters(&entered) {
                    projected.excluded.push(from);
                }
                projected.arms.extend(
                    entered
                        .iter()
                        .map(|arm| ProjectedArm::entering(from, held, arm, true)),
                );
                fitted.push(self.converts_by_itself(&entered));
                continue;
            }
            // What an error is, its object says: it is an object type of the target
            // when it has the members.
            if wanted.iter().any(|arm| self.object_may_be(held, *arm)) {
                one(None, ArmConversion::ByTag);
                settled = true;
                continue;
            }
            // Nor is it one of any other arm: it is a value of the parameter
            // that is erased there.
            if let Some(step @ IntoUnion::ErasedArm(_)) =
                self.step_into_union(held, target, scope)?
            {
                one(None, ArmConversion::Injected(step));
                continue;
            }
            let mut excluded = true;
            for (into, arm) in wanted.iter().copied().enumerate() {
                let Some((test, how)) = self.as_another_array(held, arm) else {
                    continue;
                };
                excluded = test != ArmTest::Always;
                projected.arms.push(ProjectedArm {
                    from,
                    held,
                    test,
                    into: Some(into),
                    how,
                });
                settled = true;
                if !excluded {
                    break;
                }
            }
            if excluded {
                projected.excluded.push(from);
            }
        }
        // Where every arm is read by its value, the whole union erased once and
        // recovered is the same conversion, and records one erasure. So it is
        // when the only others fit an arm of another type, unless each converts
        // by itself.
        let all_enter = fitted.len() == members.len() && fitted.iter().all(|by_itself| *by_itself);
        Ok((settled || all_enter).then_some(projected))
    }

    /// The way of a value of the class `held` into the union `target` of the
    /// arms `wanted` by its class: the same generic record at other arguments,
    /// a class above it, or one below.
    fn arm_of_its_class(
        &self,
        held: TypeId,
        target: TypeId,
        wanted: &[TypeId],
    ) -> Result<Option<(Option<usize>, ArmConversion)>, EmitError> {
        if let Some((into, _)) = self.union_member_same_nominal(held, wanted) {
            return Ok(Some((Some(into), ArmConversion::Converted)));
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(held) else {
            return Ok(None);
        };
        for ancestor in self.mir.class_mro(*name) {
            let above = wanted.iter().position(|arm| {
                matches!(self.mir.types.get(*arm), Some(Type::Class { name: class, .. }) if *class == ancestor)
                    && self.is_class_below(held, *arm)
            });
            if above.is_some() {
                return Ok(Some((above, ArmConversion::Converted)));
            }
        }
        // A builtin class is above all of the program's.
        if self.is_user_exception(held)
            && let Some(builtin) = wanted
                .iter()
                .position(|arm| self.is_py_exception_type(*arm))
        {
            return Ok(Some((Some(builtin), ArmConversion::Converted)));
        }
        Ok(self
            .class_below_in(held, target)
            .map(|_| (None, ArmConversion::Downcast)))
    }

    /// Whether `held` is a class of the program below the class `above`, one of
    /// the program too or the builtin exception that every exception class of
    /// it goes out as.
    fn is_class_below(&self, held: TypeId, above: TypeId) -> bool {
        if self.is_user_exception(held) && self.is_py_exception_type(above) {
            return true;
        }
        let types = &self.mir.types;
        matches!(
            (types.get(held), types.get(above)),
            (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. }))
                if from != to && self.mir.has_class(*to) && self.mir.class_derives_from(*from, *to)
        )
    }

    /// The one arm of the union `target` that is a class below `held`: its place,
    /// its type and its classes; `None` for none or several.
    fn class_below_in(&self, held: TypeId, target: TypeId) -> Option<(usize, TypeId, Downcast)> {
        let arms = self.concrete_union_members(target)?;
        let mut below = arms.iter().enumerate().filter_map(|(index, arm)| {
            self.downcast(held, *arm)
                .map(|downcast| (index, *arm, downcast))
        });
        let found = below.next()?;
        below.next().is_none().then_some(found)
    }

    /// The arms of `wanted` that are classes below `held`, each with its class, where
    /// an instance names its own; empty where it does not.
    fn arms_below(&self, held: TypeId, wanted: &[TypeId]) -> Vec<(usize, Symbol)> {
        let class_of = |ty| match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        };
        let Some(above) = class_of(held) else {
            return Vec::new();
        };
        let below = wanted.iter().enumerate().filter_map(|(index, arm)| {
            let class = class_of(*arm).filter(|_| self.is_class_below(*arm, held))?;
            self.tagged_instance_check(above, class)
                .is_some()
                .then_some((index, class))
        });
        below.collect()
    }

    /// Whether every value of the tuple type `source` is one of the tuple type
    /// `target` in Python, item by item: `(True, None)` of `tuple[int, str | None]`.
    pub(super) fn fits_as_tuple(&self, source: TypeId, target: TypeId) -> bool {
        crate::stdlib::is_python(self.mir)
            && matches!(
                (self.mir.types.get(source), self.mir.types.get(target)),
                (Some(Type::Tuple(from)), Some(Type::Tuple(to)))
                    if from.len() == to.len()
                        && from.iter().zip(to).all(|(one, other)| self.fits_as_item(*one, *other))
            )
    }

    /// Whether every value of `source` is one of `target`, for the items of a tuple.
    fn fits_as_item(&self, source: TypeId, target: TypeId) -> bool {
        if source == target {
            return true;
        }
        match (self.mir.types.get(source), self.mir.types.get(target)) {
            (Some(Type::Union(arms)), _) => arms.iter().all(|arm| self.fits_as_item(*arm, target)),
            (Some(Type::Optional(from, _)), Some(Type::Optional(to, _))) => {
                self.fits_as_item(*from, *to)
            }
            (Some(Type::None(_)), Some(Type::Optional(..)))
            | (Some(Type::Bool), Some(Type::PyInt | Type::Float))
            | (Some(Type::PyInt), Some(Type::Float)) => true,
            (_, Some(Type::Optional(to, _))) => self.fits_as_item(source, *to),
            (_, Some(Type::Union(arms))) => arms.iter().any(|arm| self.fits_as_item(source, *arm)),
            _ => self.is_class_below(source, target) || self.fits_as_tuple(source, target),
        }
    }

    /// The ways from the arms `members` of a union to a value of `target`, no
    /// union; `None` when none is of that type or fits it, so that the union is
    /// erased and `target` recovered.
    fn arms_at(
        &self,
        target: TypeId,
        members: &[TypeId],
        scope: &RenderScope,
    ) -> Result<Option<ProjectedArms>, EmitError> {
        let mut ways = Vec::new();
        for (from, declared) in members.iter().copied().enumerate() {
            let held = self.call_bound_member(declared, scope);
            let way = if held == target {
                // Itself, or a callee's arm at the bindings of the call
                // (`run<T>(..): T | number` at `T = number` has two).
                Way::Target
            } else if self.is_class_below(held, target) {
                Way::Upcast
            } else if self.arm_read_by_value(declared, scope).is_some() {
                Way::None
            } else {
                Way::Entering(self.entered_arms(held, &[target])?)
            };
            ways.push((from, declared, held, way));
        }
        let taken = ways
            .iter()
            .any(|(.., way)| matches!(way, Way::Target | Way::Upcast));
        let all_enter = ways.iter().all(|(.., way)| {
            matches!(way, Way::Entering(entered)
                if !entered.is_empty() && self.converts_by_itself(entered))
        });
        let holds_erased = members
            .iter()
            .any(|member| self.call_arm_erased_ty(*member, scope).is_some());
        // A Python tuple has no identity a program can write through, so each arm
        // becomes the wanted tuple item by item.
        let is_tuple = |ty| matches!(self.mir.types.get(ty), Some(Type::Tuple(_)));
        let by_items = crate::stdlib::is_python(self.mir)
            && is_tuple(target)
            && members
                .iter()
                .all(|arm| is_tuple(*arm) && self.as_another_array(*arm, target).is_some());
        // Decided before the target is asked about: an erased one is recorded
        // as an erasure of this caller.
        if !taken && !all_enter && !holds_erased && !by_items {
            return Ok(None);
        }
        // Once some arm is taken, at an erased target (`pick<T>(..): T |
        // string` called with an `any`) every other arm erases into it: none is
        // one the program narrowed away.
        let target_erased = self.renders_erased(target)?;
        let mut groups: [Vec<ProjectedArm>; 6] = Default::default();
        let [moved, widened, upcast, entering, by_tag, others] = &mut groups;
        let mut excluded = Vec::new();
        for (from, declared, held, way) in ways {
            let arm = |payload, how| ProjectedArm {
                from,
                held: payload,
                test: ArmTest::Always,
                into: None,
                how,
            };
            // Python's numeric tower: an `int | float` where a `float` is
            // declared holds a `float` (`docs/design/python-numeric-tower.md`).
            let is_int = matches!(
                (self.mir.types.get(declared), self.mir.types.get(target)),
                (Some(Type::PyInt), Some(Type::Float))
            );
            let is_target = matches!(way, Way::Target);
            if is_target {
                moved.push(arm(held, ArmConversion::Moved));
            }
            if is_int {
                widened.push(arm(held, ArmConversion::ToDouble));
            }
            // A slot for an `int` holds a member's number.
            let is_member = matches!(self.mir.types.get(target), Some(Type::PyInt | Type::PyStr))
                && matches!(self.mir.types.get(declared), Some(Type::Class { .. }))
                && crate::int_enums::member_data(self.mir, declared).is_some_and(|data| {
                    crate::int_enums::member_data(self.mir, target) == Some(data)
                });
            if is_member {
                widened.push(arm(held, ArmConversion::ToValue));
            }
            let is_above = matches!(way, Way::Upcast);
            if is_above {
                upcast.push(arm(held, ArmConversion::Converted));
            }
            let read = self.arm_read_by_value(declared, scope);
            let erases = !is_target && (target_erased || !is_above && read.is_some());
            let mut enters = false;
            if let Way::Entering(entered) = &way
                && !erases
            {
                enters = every_value_enters(entered);
                entering.extend(
                    entered
                        .iter()
                        .map(|fit| ProjectedArm::entering(from, held, fit, false)),
                );
            }
            if erases {
                by_tag.push(arm(read.unwrap_or(held), ArmConversion::ByTag));
            }
            if is_target || is_int || is_member || is_above || enters || erases {
                continue;
            }
            // What an error is, its object says (`'getResponse' in err`).
            if self.object_may_be(held, target) {
                others.push(arm(held, ArmConversion::Converted));
                continue;
            }
            // An array or an empty record that the untyped value it was read
            // from put in another arm.
            match self.as_another_array(held, target) {
                Some((test, how)) => {
                    if test != ArmTest::Always {
                        excluded.push(from);
                    }
                    others.push(ProjectedArm {
                        from,
                        held,
                        test,
                        into: None,
                        how,
                    });
                }
                None => excluded.push(from),
            }
        }
        Ok(Some(ProjectedArms {
            arms: groups.into_iter().flatten().collect(),
            excluded,
        }))
    }

    /// The arms of `targets` a value of type `member` enters
    /// (`crate::union_arm_fit`), each with whether it does as the value it is.
    fn entered_arms(
        &self,
        member: TypeId,
        targets: &[TypeId],
    ) -> Result<Vec<EnteredArm>, EmitError> {
        crate::union_arm_fit::fitting_arms(self.mir, &self.context.record_facts, member, targets)
            .into_iter()
            .map(|fit| {
                let kept = self.keeps_the_value(member, fit.arm)?;
                Ok(EnteredArm { fit, kept })
            })
            .collect()
    }

    /// Whether every value enters one of `entered` as itself or as a declared
    /// object, whose conversion its declaration spells. At any other type
    /// (`unknown`, an optional) the caller converts the union whole.
    fn converts_by_itself(&self, entered: &[EnteredArm]) -> bool {
        every_value_enters(entered)
            && entered.iter().all(|EnteredArm { fit, kept }| {
                *kept || matches!(self.mir.types.get(fit.arm), Some(Type::Class { .. }))
            })
    }

    /// Whether a value of type `source` converted to `target` is still that
    /// value: a number is, a Python tuple, whose items alone tell it, and an object
    /// when the conversion shares it ([`Self::shared_object`]).
    fn keeps_the_value(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        let is_item_by_item = crate::stdlib::is_python(self.mir)
            && matches!(self.mir.types.get(target), Some(Type::Tuple(_)));
        if is_item_by_item || matches!(self.mir.types.get(target), Some(Type::Float)) {
            return Ok(true);
        }
        Ok(self.shared_object(source, target)?.is_some())
    }

    /// How a value of the array type `held` is one of the array type `wanted`,
    /// with what has to be true for it to be; `None` when no value is both.
    ///
    /// A tuple read out of an untyped array can be in another arm than the one
    /// its place names: the two say the same of the value. So can an empty
    /// array.
    fn as_another_array(&self, held: TypeId, wanted: TypeId) -> Option<(ArmTest, ArmConversion)> {
        self.as_another_array_within(held, wanted, &mut Relation::default())
    }

    /// [`Self::as_another_array`], where `known` has the element types already compared.
    fn as_another_array_within(
        &self,
        held: TypeId,
        wanted: TypeId,
        known: &mut Relation,
    ) -> Option<(ArmTest, ArmConversion)> {
        let types = &self.mir.types;
        let mut agree = |from: TypeId, to: TypeId| self.elements_may_agree(from, to, known);
        let always = (ArmTest::Always, ArmConversion::Converted);
        match (types.get(held)?, types.get(wanted)?) {
            (Type::List(item), Type::Tuple(items)) if items.iter().all(|to| agree(*item, *to)) => {
                Some((ArmTest::Length(items.len()), ArmConversion::Converted))
            }
            (Type::Tuple(items), Type::List(item))
                if items.iter().all(|from| agree(*from, *item)) =>
            {
                Some(always)
            }
            (Type::Tuple(from), Type::Tuple(to))
                if from.len() == to.len()
                    && from.iter().zip(to).all(|(one, other)| agree(*one, *other)) =>
            {
                Some(always)
            }
            (Type::List(from), Type::List(to)) if agree(*from, *to) => Some(always),
            (Type::List(_), Type::List(_)) => Some((ArmTest::Empty, ArmConversion::EmptyArray)),
            _ => None,
        }
    }

    /// Whether some value is of both element types: they are one type, one is a
    /// class below the other or a number Python takes for it, one of them is a union
    /// with an arm that agrees, or they are two arrays whose elements do. An absent
    /// value is one of any optional.
    fn elements_may_agree(&self, held: TypeId, wanted: TypeId, known: &mut Relation) -> bool {
        let types = &self.mir.types;
        known.ask(types, (held, wanted), |open| {
            let (from, to) = (peel_optional(types, held).0, peel_optional(types, wanted).0);
            if from == to || to != wanted && matches!(types.get(from), Some(Type::None(_))) {
                return true;
            }
            match (types.get(from), types.get(to)) {
                (Some(Type::Union(arms)), _) => arms
                    .iter()
                    .any(|arm| self.elements_may_agree(*arm, to, open)),
                (_, Some(Type::Union(arms))) => arms
                    .iter()
                    .any(|arm| self.elements_may_agree(from, *arm, open)),
                (Some(Type::List(from_item)), Some(Type::List(to_item))) => {
                    self.elements_may_agree(*from_item, *to_item, open)
                }
                (Some(Type::Tuple(_)), Some(Type::Tuple(_))) => {
                    self.as_another_array_within(from, to, open).is_some()
                }
                (Some(Type::Bool), Some(Type::PyInt | Type::Float))
                | (Some(Type::PyInt), Some(Type::Float)) => crate::stdlib::is_python(self.mir),
                _ => self.is_class_below(from, to),
            }
        })
    }

    /// The single arm of `targets` that instantiates the same named class or
    /// interface as `member` with different type arguments, if exactly one
    /// does.
    pub(super) fn union_member_same_nominal(
        &self,
        member: TypeId,
        targets: &[TypeId],
    ) -> Option<(usize, TypeId)> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(member) else {
            return None;
        };
        let mut found = targets.iter().enumerate().filter(|(_, target)| {
            **target != member
                && matches!(self.mir.types.get(**target), Some(Type::Class { name: other, .. }) if other == name)
        });
        let (index, target) = found.next()?;
        found.next().is_none().then_some((index, *target))
    }
}

/// How a value in one arm of a union is one of a type that is no union.
enum Way {
    /// It is of that type.
    Target,
    /// It is of a class below it.
    Upcast,
    /// TypeScript assigns it, by these; none when it does not.
    Entering(Vec<EnteredArm>),
    /// By its value alone.
    None,
}

impl ProjectedArm {
    /// The way of a value of `held` in the arm `from` that enters `entered`, an
    /// arm of the target when it `is_union`.
    fn entering(from: usize, held: TypeId, entered: &EnteredArm, is_union: bool) -> Self {
        let tests = &entered.fit.tests;
        Self {
            from,
            held,
            test: if tests.is_empty() {
                ArmTest::Always
            } else {
                ArmTest::Literals(tests.clone())
            },
            into: is_union.then_some(entered.fit.index),
            how: ArmConversion::Converted,
        }
    }
}

/// The writing.
impl FunctionEmitter<'_> {
    /// Write `value` of the first of `ends` as one of the second, a type of a
    /// slot read in `slot`, when either is a union with an enum.
    ///
    /// # Errors
    /// When what an arm holds cannot be converted.
    pub(super) fn write_union_step(
        &self,
        step: &UnionStep,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        slot: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        match step {
            UnionStep::Into(step) => self.write_into_union(*step, value, ends, slot),
            UnionStep::OutOf(step) => self.write_out_of_union(step, value, ends, slot),
        }
    }

    /// Wrap a concrete value in the matching variant of a target union; `None`
    /// when it has none.
    pub(super) fn inject_union_value(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        self.step_into_union(source, target, scope)?
            .map(|step| self.write_into_union(step, value, (source, target), scope))
            .transpose()
    }

    /// Project a guarded union value into a concrete member or narrower union;
    /// `None` when it has no arm for either.
    pub(super) fn project_union_value(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        slot: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        self.out_of_union(source, target, slot)?
            .map(|step| self.write_out_of_union(&step, value, (source, target), slot))
            .transpose()
    }

    /// Write a value into an arm of the union `target`.
    fn write_into_union(
        &self,
        step: IntoUnion,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let name = self.union_name(target);
        let routed = |erased: &RustExpr| {
            RustExpr::atom_on(
                &name,
                format!("{name}::from_smelt_unknown({})", erased.delimited()),
            )
        };
        let (index, held) = match step {
            IntoUnion::Arm(index)
                if let Some(sorted) = self.sorted_int(value, source, (target, index))? =>
            {
                return Ok(sorted);
            }
            IntoUnion::Arm(index) => (index, value.clone()),
            IntoUnion::ConvertedArm(index) => {
                let arm = self
                    .concrete_union_members(target)
                    .and_then(|members| members.get(index).copied())
                    .ok_or_else(|| EmitError::new("internal: a union has no such arm"))?;
                (index, self.rendered_at_type(value, source, arm, scope)?)
            }
            IntoUnion::ErasedArm(index) => (index, self.erase_rendered(value, source)?),
            IntoUnion::ByDiscriminant => return Ok(routed(&self.erase_rendered(value, source)?)),
            IntoUnion::OfParameter => {
                return Ok(routed(&RustExpr::chain(format!(
                    "({}).into_smelt_unknown()",
                    value.delimited()
                ))));
            }
            IntoUnion::OfErased => return Ok(routed(value)),
        };
        Ok(RustExpr::opaque(self.in_arm(
            target,
            index,
            held.delimited(),
        )))
    }

    /// Write a Python `int` into the arm of `entered` that its value belongs in:
    /// the one of an `IntEnum` when it is a member of that, else its own. `None`
    /// when no `int` holds a member, or the union has no arm for one.
    fn sorted_int(
        &self,
        value: &RustExpr,
        source: TypeId,
        entered: (TypeId, usize),
    ) -> Result<Option<RustExpr>, EmitError> {
        let (union, own) = entered;
        if self.mir.types.get(source) != Some(&Type::PyInt)
            || !self.context.demand().has(Need::IntMembers)
        {
            return Ok(None);
        }
        let name = self.union_name(union);
        let members = self.concrete_union_members(union).unwrap_or_default();
        let mut tests = String::new();
        for (index, member) in members.iter().enumerate() {
            let is_enum = matches!(self.mir.types.get(*member), Some(Type::Class { name: class_name, .. })
                if self.mir.class_named(*class_name).is_some_and(|class| crate::int_enums::enum_data(class) == Some(smelt_hir::PyEnumData::Int)));
            if is_enum {
                let class = self.rendered_type(*member)?;
                tests.push_str(&format!(
                    "if let Some(smelt_member) = smelt_int.as_member::<{class}>() {{ {name}::M{index}(smelt_member) }} else "
                ));
            }
        }
        Ok((!tests.is_empty()).then(|| {
            RustExpr::atom(format!(
                "{{ let smelt_int = {}; {tests}{{ {name}::M{own}(smelt_int) }} }}",
                value.delimited()
            ))
        }))
    }

    /// Write the union `value` as a value of the second of `ends`.
    fn write_out_of_union(
        &self,
        step: &OutOfUnion,
        value: &RustExpr,
        (source, target): (TypeId, TypeId),
        slot: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let scope = &self.render_scope().within(slot);
        let members = self.concrete_union_members(source).unwrap_or_default();
        let each = |write: &dyn Fn(TypeId) -> Result<RustExpr, EmitError>| {
            let arms = members
                .iter()
                .enumerate()
                .map(|(index, member)| {
                    Ok(self.taken_arm(source, index, "value", write(*member)?.delimited()))
                })
                .collect::<Result<Vec<_>, EmitError>>()?;
            Ok(RustExpr::atom(format!(
                "match {} {{ {} }}",
                value.delimited(),
                arms.join(", ")
            )))
        };
        let held = RustExpr::path("value");
        match step {
            OutOfUnion::Awaited => each(&|member| {
                let (false, Some(&Type::Future(awaited))) = (
                    matches!(self.mir.types.get(member), Some(Type::Future(_))),
                    self.mir.types.get(target),
                ) else {
                    return self.rendered_at_type(&held, member, target, scope);
                };
                let resolved = self.rendered_at_type(&held, member, awaited, scope)?;
                Ok(RustExpr::chain(format!(
                    "SmeltFuture::<{}>::resolved({})",
                    self.rendered_type(awaited)?,
                    resolved.delimited()
                )))
            }),
            // The arms hold the caller's types: the call's bindings say nothing
            // about a parameter these spell.
            OutOfUnion::Flattened => {
                let caller = self.render_scope();
                each(&|member| {
                    let bound = self.call_bound_member(member, scope);
                    self.rendered_at_type(&held, bound, target, &caller)
                })
            }
            OutOfUnion::SharedCall => {
                each(&|member| self.rendered_at_type(&held, member, target, scope))
            }
            OutOfUnion::Arms(projected) => {
                let arms = projected
                    .arms
                    .iter()
                    .map(|arm| self.write_projected_arm(arm, (source, target), scope))
                    .collect::<Result<Vec<_>, _>>()?;
                let fallback = self.excluded_union_arms(
                    source,
                    members,
                    |index| !projected.excluded.contains(&index),
                    target,
                )?;
                Ok(RustExpr::atom(format!(
                    "match {} {{ {}{fallback} }}",
                    value.delimited(),
                    arms.join(", ")
                )))
            }
        }
    }

    /// Write one way out of the union `source` to a value of `target`, as an
    /// arm of a `match`.
    fn write_projected_arm(
        &self,
        arm: &ProjectedArm,
        (source, target): (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let value = RustExpr::path("value");
        let wanted = match arm.into {
            Some(index) => self
                .concrete_union_members(target)
                .and_then(|members| members.get(index).copied())
                .ok_or_else(|| EmitError::new("internal: a union has no such arm"))?,
            None => target,
        };
        let guard = match &arm.test {
            ArmTest::Always => String::new(),
            ArmTest::Literals(tests) => {
                let tests = tests
                    .iter()
                    .map(|test| self.literal_test(&value, arm.held, test))
                    .collect::<Result<Vec<_>, EmitError>>()?;
                format!(" if {}", tests.join(" && "))
            }
            ArmTest::Length(items) => format!(" if value.len() == {items}"),
            ArmTest::Empty => " if value.is_empty()".to_owned(),
            ArmTest::InstanceOf(class) => {
                let Some(Type::Class { name: above, .. }) = self.mir.types.get(arm.held) else {
                    return Err(EmitError::new("internal: an instance is of no class"));
                };
                let is_one = self
                    .tagged_instance_check(*above, *class)
                    .ok_or_else(|| EmitError::new("internal: an instance names no class"))?;
                format!(" if {}", is_one("value"))
            }
        };
        let converted = match arm.how {
            ArmConversion::Moved => value,
            ArmConversion::Converted => self.rendered_at_type(&value, arm.held, wanted, scope)?,
            ArmConversion::ByTag => self.erased_arm_at(arm.held, target, scope)?,
            ArmConversion::Downcast => self.write_arm_downcast(arm.held, target)?,
            ArmConversion::Injected(step) => {
                self.write_into_union(step, &value, (arm.held, target), scope)?
            }
            ArmConversion::EmptyArray => {
                let Some(Type::List(item)) = self.mir.types.get(wanted) else {
                    return Err(EmitError::new("internal: an array type was expected"));
                };
                RustExpr::atom(format!(
                    "SmeltList::with_id(value.id(), Vec::<{}>::new())",
                    self.rust_type(*item, false, &scope.substitution())?
                ))
            }
            ArmConversion::ToDouble => value.postfix(".to_f64_lossy()"),
            ArmConversion::ToValue
                if self.mir.types.get(wanted) == Some(&Type::PyInt)
                    && self.context.demand().has(Need::IntMembers) =>
            {
                self.member_at_value(&value, arm.held, wanted)?
            }
            ArmConversion::ToValue => {
                crate::int_enums::held_value_text(self.mir, self.context, arm.held, "value")
                    .map(|text| RustExpr::atom(format!("{text}.clone()")))
                    .ok_or_else(|| EmitError::new("internal: a member has a value"))?
            }
        };
        let taken = match arm.into {
            Some(index) => self.in_arm(target, index, converted.delimited()),
            None => converted.delimited().to_owned(),
        };
        let read = crate::shared_arms::taken(self.mir, (source, arm.held), "value", &taken);
        let name = self.union_name(source);
        Ok(format!("{name}::M{}(value){guard} => {read}", arm.from))
    }

    /// `value`, held at the class `held`, at the one arm of the union `target`
    /// that is a class below it: the same instance when it is one of that class,
    /// else JavaScript's `TypeError`.
    fn write_arm_downcast(&self, held: TypeId, target: TypeId) -> Result<RustExpr, EmitError> {
        let (index, arm, classes) = self
            .class_below_in(held, target)
            .ok_or_else(|| EmitError::new("internal: a union has no arm below a class"))?;
        let downcast = self.write_downcast(&classes, arm)?;
        self.context.note_emitted_need(Need::UnionArmExcluded);
        Ok(RustExpr::atom(format!(
            "{{ let smelt_struct_value = value; match {downcast} {{ Some(smelt_downcast) => {}::M{index}(smelt_downcast), None => smelt_throw_union_arm(\"{}\", \"{}\") }} }}",
            self.union_name(target),
            self.js_type_name(target).escape_default(),
            self.js_type_name(held).escape_default(),
        )))
    }

    /// The value of an arm holding `held` (an arm that mentions an erased type
    /// parameter, [`Self::call_arm_erased_ty`]) at `target`: a bare erased value
    /// is recovered at `target` directly, any other one crosses the carrier, so
    /// that its run-time tag picks the target's arm.
    fn erased_arm_at(
        &self,
        held: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let value = RustExpr::path("value");
        let is_erased = |ty| matches!(self.mir.types.get(ty), Some(Type::Unknown));
        if held == target {
            return Ok(value);
        }
        if is_erased(held) || is_erased(target) {
            return self.rendered_at_type(&value, held, target, scope);
        }
        let erased = self.erase_rendered(&value, held)?;
        self.extract_rendered(&erased, target, scope)
    }

    /// Whether the property `wanted` names, of `value` stored as `owner`, holds
    /// one of its literals.
    fn literal_test(
        &self,
        value: &RustExpr,
        owner: TypeId,
        wanted: &LiteralTest,
    ) -> Result<String, EmitError> {
        let place = if self.is_reference_class_type(owner) {
            self.reference_field_read_place(value.delimited(), owner, wanted.field)?
        } else {
            let field = value.postfix(format!(
                ".{}",
                self.context.names().field_text(self.mir, wanted.field)
            ));
            if crate::presence_storage::is_presence_field_of_type(self.mir, owner, wanted.field) {
                crate::presence_storage::read_place(&field)
                    .delimited()
                    .to_owned()
            } else {
                field.delimited().to_owned()
            }
        };
        let (held, read) = match self.mir.types.get(wanted.ty) {
            Some(Type::Optional(inner, _)) => (*inner, "*smelt_literal".to_owned()),
            _ => (wanted.ty, place.clone()),
        };
        let comparisons = wanted
            .literals
            .iter()
            .filter_map(|literal| match literal {
                smelt_hir::Literal::String(text) => Some(format!("{read} == {text:?}")),
                smelt_hir::Literal::StringUnits(units) => {
                    Some(format!("{read}.units() == {units:?}"))
                }
                smelt_hir::Literal::Bool(true) => Some(read.clone()),
                smelt_hir::Literal::Bool(false) => Some(format!("!{read}")),
                smelt_hir::Literal::Float(number) => Some(format!("{read} == {number:?}_f64")),
                smelt_hir::Literal::Int(number) => Some(format!("{read} == {number}_f64")),
                smelt_hir::Literal::BigInt(_)
                | smelt_hir::Literal::Symbol(_)
                | smelt_hir::Literal::Undefined
                | smelt_hir::Literal::None
                | smelt_hir::Literal::Declined => None,
            })
            .collect::<Vec<_>>();
        // A literal no emitted value compares to is never held.
        let options = match comparisons.as_slice() {
            [] => "false".to_owned(),
            [only] => only.clone(),
            several => format!("({})", several.join(" || ")),
        };
        Ok(if held == wanted.ty {
            options
        } else {
            format!("({place}).as_ref().is_none_or(|smelt_literal| {options})")
        })
    }
}
