//! Set emission helpers.

use super::call::RenderedCall;
use super::early_argument::{EarlyArgument, in_block};
use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Converts a set containment operation to Rust text.
    pub(super) fn set_contains_expr(
        &self,
        set: &Operand,
        item: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let set_ty = self.operand_ty(set)?;
        let Some(Type::Set(set_item_ty)) = self.mir.types.get(set_ty) else {
            return Ok(RustExpr::path("false"));
        };
        let item_ty = *set_item_ty;
        let needle_ty = self.operand_ty(item)?;
        // A `T | undefined` needle (e.g. `set.has(sample(set))`) still checks
        // containment against a `Set<T>`: unwrap the optional and guard on
        // `Some`, since a `None`/`undefined` needle is never an element of a set
        // of non-optional `T`. The narrowed `smelt_needle` already has the
        // element type, so it feeds the same per-element comparison directly. A
        // set of erased values may hold an `undefined`, so the needle is looked
        // for as it is.
        if needle_ty != item_ty
            && !self.renders_erased(item_ty)?
            && let Some(Type::Optional(opt_inner, _)) = self.mir.types.get(needle_ty)
        {
            let inner = *opt_inner;
            // Read by borrow: both branches use `&self` methods
            // (`contains`, `iter().any`).
            let set_text = self.operand_borrow_expr(set)?;
            let body = if inner == item_ty {
                // The narrowed needle has the element type, so the container's
                // own `contains` applies the correct membership (SameValueZero
                // through `SmeltJsSet`, value equality for the `HashSet` backing).
                format!(
                    "{set_text}.contains(&smelt_needle)",
                    set_text = set_text.tight()
                )
            } else if matches!(
                self.mir.types.get(inner),
                Some(Type::Unknown | Type::TypeParam { .. })
            ) {
                // An erased needle compares against each element erased to the
                // runtime `SmeltUnknown` value (JS `Set.prototype.has`).
                let erased =
                    self.erase_rendered(&RustExpr::path("smelt_value").cloned_value(), item_ty)?;
                self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "{set_text}.iter().any(|smelt_value| ({erased}).same_key(&smelt_needle))",
                        set_text = set_text.tight(),
                        erased = erased.delimited()
                    ),
                )
            } else if self.union_has_member(item_ty, inner)
                || self.keeps_identity_at(inner, item_ty)
            {
                let seen = self.rendered_at_type(
                    &RustExpr::path("smelt_needle"),
                    inner,
                    item_ty,
                    &self.render_scope(),
                )?;
                format!(
                    "{set_text}.contains(&{seen})",
                    set_text = set_text.tight(),
                    seen = seen.tight()
                )
            } else {
                return Ok(RustExpr::path("false"));
            };
            return Ok(RustExpr::atom(format!(
                "{{ match {} {{ Some(smelt_needle) => {body}, None => false }} }}",
                self.operand_expr(item)?.delimited()
            )));
        }
        // A Python value of no static type is a member when some value of the
        // item type equals it (`1.0 in {1}`); one of another type is not.
        if self.is_untyped_key_of(item, item_ty)? {
            return Ok(RustExpr::atom(format!(
                "{{ match {}.as_member() {{ Some(smelt_needle) => {}.contains(&smelt_needle), None => false }} }}",
                self.operand_borrow_expr(item)?.tight(),
                self.operand_borrow_expr(set)?.tight()
            )));
        }
        // `shared_reference_argument_expr` parenthesizes a coerced needle, so the
        // reference wraps the whole cast (`&(x as f64)`) rather than casting a
        // reference (`&x as f64`, an invalid `&i64 as f64`), and hands over the
        // place itself when no coercion is needed.
        //
        // Membership goes through the container's own `contains`. For the
        // `HashSet` backing (`bool`/`i64`/`String`) that is value equality, which
        // matches JS SameValueZero for those primitives. For every other element
        // type the set is a `SmeltJsSet`, whose `contains` applies SameValueZero
        // via each element's erased runtime value: `NaN` equals `NaN`, `+0`
        // equals `-0`, and objects/functions match by reference identity — the
        // JS `Set.prototype.has` semantics — rather than `HashSet`'s structural
        // `Eq`.
        Ok({
            let receiver = self.operand_borrow_expr(set)?;
            let sought = self.shared_reference_argument_expr(item, item_ty)?;
            let found = receiver.postfix(format!(".contains({})", sought.delimited()));
            self.unless_a_set(item_ty, &sought, found)
        })
    }

    /// `found`, the search for `sought` in a set of items of type `item_ty`; `false` for
    /// a Python set, which has no hash and is a member of none.
    fn unless_a_set(&self, item_ty: TypeId, sought: &RustExpr, found: RustExpr) -> RustExpr {
        if !matches!(self.mir.types.get(item_ty), Some(Type::PyValue)) {
            return found;
        }
        RustExpr::atom(format!(
            "(!{}.is_set() && {})",
            sought.tight(),
            found.delimited()
        ))
    }

    /// Whether `item` is a Python value of no static type looked up in a set
    /// whose items have one.
    pub(super) fn is_untyped_key_of(
        &self,
        item: &Operand,
        item_ty: TypeId,
    ) -> Result<bool, EmitError> {
        let needle_ty = self.operand_ty(item)?;
        Ok(needle_ty != item_ty && matches!(self.mir.types.get(needle_ty), Some(Type::PyValue)))
    }

    /// Converts a set disjointness predicate to Rust text.
    pub(super) fn set_disjoint_expr(
        &self,
        left: &Operand,
        right: &Operand,
    ) -> Result<RustExpr, EmitError> {
        self.validate_set_pair_operands(left, right, "set isdisjoint")?;
        Ok({
            let receiver = self.operand_expr(left)?;
            receiver.postfix(format!(
                ".is_disjoint(&{})",
                self.operand_expr(right)?.tight()
            ))
        })
    }

    /// Converts a set relation predicate to Rust text.
    pub(super) fn set_relation_expr(
        &self,
        op: smelt_hir::SetRelationOp,
        left: &Operand,
        right: &Operand,
    ) -> Result<RustExpr, EmitError> {
        self.validate_set_pair_operands(left, right, "set relation")?;
        let left_text = self.operand_expr(left)?;
        let right_text = self.operand_expr(right)?;
        // MIR operands are places and constants, so reading each twice for a
        // proper relation evaluates nothing twice.
        let (method, proper) = match op {
            smelt_hir::SetRelationOp::IsSubset => ("is_subset", None),
            smelt_hir::SetRelationOp::IsSuperset => ("is_superset", None),
            smelt_hir::SetRelationOp::IsProperSubset => ("is_subset", Some("<")),
            smelt_hir::SetRelationOp::IsProperSuperset => ("is_superset", Some(">")),
        };
        let relation = left_text.postfix(format!(".{method}(&{})", right_text.tight()));
        Ok(match proper {
            None => relation,
            Some(size_order) => RustExpr::loose(format!(
                "{left_len} {size_order} {right_len} && {relation}",
                left_len = left_text.postfix(".len()").tight(),
                right_len = right_text.postfix(".len()").tight(),
                relation = relation.tight(),
            )),
        })
    }

    /// Converts a set insertion operation to Rust text.
    pub(super) fn set_add_expr(
        &self,
        set: &Operand,
        item: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if !self.answers_target_or_nothing(dest_ty, self.operand_ty(set)?) {
            return Err(EmitError::new(
                "set add destination must be None or the receiver set type",
            ));
        }
        let (binding, insert, receiver) = self.set_insert(set, item)?;
        Ok(RustExpr::atom(format!(
            "{{ {binding}{}; {} }}",
            insert.delimited(),
            self.changed_in_place(set, &receiver, dest_ty)?.tight()
        )))
    }

    /// What is bound ahead of the insertion, the insertion, and the set it is
    /// made into.
    pub(super) fn set_insert(
        &self,
        set: &Operand,
        item: &Operand,
    ) -> Result<(String, RustExpr, RustExpr), EmitError> {
        let (Operand::Copy(place) | Operand::Move(place)) = set else {
            return Err(EmitError::new("set add receiver must be a place operand"));
        };
        let set_text = self.assignment_place_expr(place)?;
        let Some(Type::Set(item_ty)) = self.mir.types.get(self.operand_ty(set)?) else {
            return Err(EmitError::new("set add receiver must be a set"));
        };
        let early = Self::argument_before_guard(
            place,
            item,
            self.value_at_type(item, *item_ty)?,
            "smelt_item",
        );
        // Both backings (`HashSet` for value-equality primitives, `SmeltJsSet`
        // for everything else) expose an `insert` that dedups, so a single
        // insertion shape works for every element type — including `f64`, whose
        // `SmeltJsSet` insert applies SameValueZero (`NaN` equals `NaN`).
        let insert = set_text.postfix(format!(".insert({})", early.text.delimited()));
        Ok((early.binding, insert, set_text))
    }

    /// Takes `item` out of `set`: whether it was there.
    fn set_removal(&self, set: &Operand, item: &Operand) -> Result<RustExpr, EmitError> {
        let set_ty = self.operand_ty(set)?;
        let Some(Type::Set(item_ty)) = self.mir.types.get(set_ty) else {
            return Err(EmitError::new("set remove receiver must be a set"));
        };
        let (Operand::Copy(place) | Operand::Move(place)) = set else {
            return Err(EmitError::new(
                "set remove receiver must be a place operand",
            ));
        };
        let set_text = self.assignment_place_expr(place)?;
        // Coerce the removed item to the set's element type so removing a
        // concrete value (e.g. a `number`) from an erased `Set<unknown>` erases
        // the key the same way `set_add_expr` erases inserted items; the set
        // stores `SmeltUnknown`, so the lookup key must be erased to match.
        // Whether the item was there. A Python value of no static type is
        // looked up as in `set_contains_expr`.
        if self.is_untyped_key_of(item, *item_ty)? {
            let EarlyArgument { binding, text } =
                Self::argument_before_guard(place, item, self.operand_expr(item)?, "smelt_key");
            Ok(in_block(
                &binding,
                RustExpr::atom(format!(
                    "(match {}.as_member() {{ Some(smelt_item) => {}.remove(&smelt_item), None => false }})",
                    text.tight(),
                    set_text.tight()
                )),
            ))
        } else {
            let (binding, item_text) = if Self::is_read_early(place, item) {
                let owned = self.value_at_type(item, *item_ty)?;
                EarlyArgument::bound("smelt_item", &owned).by_reference()
            } else {
                (
                    String::new(),
                    self.shared_reference_argument_expr(item, *item_ty)?,
                )
            };
            Ok(in_block(
                &binding,
                self.unless_a_set(
                    *item_ty,
                    &item_text,
                    set_text.postfix(format!(".remove({})", item_text.delimited())),
                ),
            ))
        }
    }

    /// Converts a set removal operation to Rust text.
    pub(super) fn set_remove_expr(
        &self,
        op: smelt_hir::SetRemoveOp,
        set: &Operand,
        item: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let removed = self.set_removal(set, item)?;
        match op {
            smelt_hir::SetRemoveOp::Delete => {
                if !matches!(self.mir.types.get(dest_ty), Some(Type::Bool)) {
                    return Err(EmitError::new("set delete destination must be bool"));
                }
                self.where_sought(set, item, removed, &RustExpr::path("false"))
            }
            smelt_hir::SetRemoveOp::Discard => {
                if !matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
                    return Err(EmitError::new("set discard destination must be None"));
                }
                Ok(RustExpr::atom(format!(
                    "{{ {removed}; () }}",
                    removed = removed.tight()
                )))
            }
            smelt_hir::SetRemoveOp::Remove => Err(EmitError::new(
                "Python's set.remove() is a call that can raise",
            )),
        }
    }

    /// Renders Python's `s.remove(item)`, which raises a `KeyError` whose one
    /// argument is the item where the set has none.
    pub(super) fn python_set_remove_call(
        &self,
        set: &Operand,
        item: &Operand,
    ) -> Result<RenderedCall, EmitError> {
        let item_ty = self.operand_ty(item)?;
        // A function is handed on as its handle, so it is held for both reads.
        if self.holds_function(item_ty)
            && let Operand::Copy(place) | Operand::Move(place) = set
        {
            return Ok(RenderedCall::propagating(RustExpr::atom(format!(
                "{{ let smelt_key: {} = {}; if {}.remove(&smelt_key) {{ Ok(()) }} else {{ Err(smelt_py_key_error(&smelt_key)) }} }}",
                self.rendered_type(item_ty)?,
                self.value_at_type(item, item_ty)?.delimited(),
                self.assignment_place_expr(place)?.tight(),
            ))));
        }
        let removed = self.set_removal(set, item)?;
        let raised = self.raised_key_text(
            &RustExpr::loose(format!("&{}", self.operand_expr(item)?.tight())),
            item_ty,
        )?;
        Ok(RenderedCall::propagating(RustExpr::atom(format!(
            "if {removed} {{ Ok(()) }} else {{ Err(smelt_py_key_error({raised})) }}",
            removed = removed.delimited()
        ))))
    }

    /// Converts a set copy operation to Rust text.
    pub(super) fn set_copy_expr(
        &self,
        set: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let set_ty = self.operand_ty(set)?;
        if !matches!(self.mir.types.get(set_ty), Some(Type::Set(_))) {
            return Err(EmitError::new("set copy receiver must be a set"));
        }
        if dest_ty != set_ty {
            return Err(EmitError::new(
                "set copy destination must match the receiver set type",
            ));
        }
        // A set handle's `.clone()` is the SAME set (shared store, same id);
        // a copy is a new set with its own id and members.
        Ok(self.operand_borrow_expr(set)?.postfix(".fresh_copy()"))
    }

    /// Converts a set algebra operation to Rust text.
    pub(super) fn set_binary_expr(
        &self,
        op: smelt_hir::SetBinaryOp,
        left: &Operand,
        right: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let left_ty = self.operand_ty(left)?;
        if self.operand_ty(right)? != left_ty {
            return Err(EmitError::new(
                "set algebra operands must have the same set type",
            ));
        }
        if !matches!(self.mir.types.get(left_ty), Some(Type::Set(_))) {
            return Err(EmitError::new("set algebra operands must be sets"));
        }
        if dest_ty != left_ty {
            return Err(EmitError::new(
                "set algebra destination must match the operand set type",
            ));
        }
        // The algebra helpers answer owned members (a set is a shared store
        // read by snapshot), and collecting them mints the NEW set JS returns.
        Ok(self.set_members_of(op, left, right)?.postfix(".collect()"))
    }

    /// The members of `left` and `right` that `op` answers, as an iterator.
    ///
    /// Two equal members of a union, or of an `Any`, may be two objects, `1` and `1.0`:
    /// Python's intersection answers those of the smaller set, and of `right` where
    /// neither is smaller.
    fn set_members_of(
        &self,
        op: smelt_hir::SetBinaryOp,
        left: &Operand,
        right: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let method = match op {
            smelt_hir::SetBinaryOp::Union => "union",
            smelt_hir::SetBinaryOp::Intersection => "intersection",
            smelt_hir::SetBinaryOp::Difference => "difference",
            smelt_hir::SetBinaryOp::SymmetricDifference => "symmetric_difference",
        };
        let (one, other) = (self.operand_expr(left)?, self.operand_expr(right)?);
        let tells_objects_apart = match self.mir.types.get(self.operand_ty(left)?) {
            Some(Type::Set(item)) => self.equal_members_differ(*item),
            _ => false,
        };
        if op == smelt_hir::SetBinaryOp::Intersection && tells_objects_apart {
            return Ok(RustExpr::atom(format!(
                "(if {second}.len() <= {first}.len() {{ {second}.intersection(&{first}) }} else {{ {first}.intersection(&{second}) }})",
                first = one.tight(),
                second = other.tight()
            )));
        }
        Ok(one.postfix(format!(".{method}(&{})", other.tight())))
    }

    /// Whether two members of type `item` that are equal may print otherwise: a Python
    /// union of numbers or with an `Enum`, or an `Any`.
    fn equal_members_differ(&self, item: TypeId) -> bool {
        match self.mir.types.get(item) {
            Some(Type::PyValue) => true,
            Some(Type::Union(arms)) => {
                let is_number = |arm: &&TypeId| {
                    matches!(
                        self.mir.types.get(**arm),
                        Some(
                            Type::PyInt
                                | Type::Float
                                | Type::Bool
                                | Type::PyStr
                                | Type::Variants(_)
                                | Type::Class { .. }
                        )
                    )
                };
                let is_python = |arm: &TypeId| {
                    matches!(
                        self.mir.types.get(*arm),
                        Some(Type::PyInt | Type::PyStr | Type::Variants(_))
                    )
                };
                arms.iter().any(is_python) && arms.iter().filter(is_number).count() > 1
            }
            _ => false,
        }
    }

    /// Converts an in-place set update (`s |= t`) to Rust text.
    ///
    /// The new members are computed into an owned snapshot first, so an
    /// operand that is the set itself (`s |= s`) reads its members before
    /// they change, then the shared store is cleared and refilled: every
    /// handle of the set (its aliases) sees the result, and its identity is
    /// kept.
    pub(super) fn set_update_expr(
        &self,
        op: smelt_hir::SetBinaryOp,
        set: &Operand,
        other: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let set_ty = self.operand_ty(set)?;
        if self.operand_ty(other)? != set_ty
            || !matches!(self.mir.types.get(set_ty), Some(Type::Set(_)))
        {
            return Err(EmitError::new(
                "an in-place set update needs two sets of one type",
            ));
        }
        if !matches!(self.mir.types.get(dest_ty), Some(Type::None(_))) {
            return Err(EmitError::new("an in-place set update answers None"));
        }
        let (Operand::Copy(place) | Operand::Move(place)) = set else {
            return Err(EmitError::new(
                "an in-place set update needs a place receiver",
            ));
        };
        let members = self
            .set_members_of(op, set, other)?
            .postfix(".collect::<::std::vec::Vec<_>>()");
        let place_text = self.assignment_place_expr(place)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_members = {members}; {place}.clear(); {place}.extend(smelt_members); () }}",
            members = members.delimited(),
            place = place_text.tight(),
        )))
    }

    /// Converts a set projection operation to Rust text.
    pub(super) fn set_projection_expr(
        &self,
        op: smelt_hir::SetProjectionOp,
        set: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let set_ty = self.operand_ty(set)?;
        let Some(Type::Set(item_ty)) = self.mir.types.get(set_ty) else {
            return Err(EmitError::new("set projection receiver must be a set"));
        };
        match (op, self.mir.types.get(dest_ty)) {
            (smelt_hir::SetProjectionOp::Values, Some(Type::List(inner))) if inner == item_ty => {}
            (smelt_hir::SetProjectionOp::Entries, Some(Type::List(entry_ty)))
                if matches!(
                    self.mir.types.get(*entry_ty),
                    Some(Type::Tuple(items))
                        if matches!(items.as_slice(), [left, right] if left == item_ty && right == item_ty)
                ) => {}
            _ => {
                return Err(EmitError::new(
                    "set projection destination does not match projection type",
                ));
            }
        }
        // A last-use local can hand off its ordered buffer. IntoIterator
        // takes it only when the runtime handle is unique, otherwise it
        // snapshots the members just as a borrowed projection does.
        if matches!(op, smelt_hir::SetProjectionOp::Values)
            && matches!(set, Operand::Move(Place::Local(_)))
            && !self.operand_renders_as_shared_reference(set)
        {
            return Ok(self
                .operand_expr(set)?
                .postfix(".into_iter().collect::<Vec<_>>()"));
        }
        let set_text = self.operand_borrow_expr(set)?;
        match op {
            smelt_hir::SetProjectionOp::Values => Ok(RustExpr::atom_on(
                &set_text,
                format!(
                    "{set_text}.iter().collect::<Vec<_>>()",
                    set_text = set_text.tight()
                ),
            )),
            smelt_hir::SetProjectionOp::Entries => Ok(RustExpr::atom_on(
                &set_text,
                format!(
                    "{set_text}.iter().map(|smelt_value| (smelt_value.clone(), smelt_value.clone())).collect::<Vec<_>>()",
                    set_text = set_text.tight()
                ),
            )),
        }
    }

    /// Validates two same-typed set operands.
    pub(super) fn validate_set_pair_operands(
        &self,
        left: &Operand,
        right: &Operand,
        context: &str,
    ) -> Result<TypeId, EmitError> {
        let left_ty = self.operand_ty(left)?;
        if self.operand_ty(right)? != left_ty {
            return Err(EmitError::new(format!(
                "{context} operands must have the same set type"
            )));
        }
        if !matches!(self.mir.types.get(left_ty), Some(Type::Set(_))) {
            return Err(EmitError::new(format!("{context} operands must be sets")));
        }
        Ok(left_ty)
    }
}
