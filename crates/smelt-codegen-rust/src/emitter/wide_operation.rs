//! Operations on a typed Python container that may hold a value of another type.
//!
//! ```py
//! numbers = [1, 2]
//! anything: Any = numbers
//! anything.append("three")
//! print(numbers[1:])   # [2, 'three']
//! ```
//!
//! While a list holds such an item its typed buffer cannot answer
//! (`runtime/py_wide.rs`), but an operation that changes or copies the list has
//! no use for an `int`. Each has a method of the dynamic value that does the
//! same ([`dynamic_form`]), and runs as that one until no such item is left. The
//! same for a dictionary and a set:
//!
//! ```text
//! if xs.is_strayed() { <the dynamic value's method> } else { <the typed operation> }
//! ```
//!
//! A list it answers holds the item in its turn. A result of a narrow type
//! (`xs.pop()` of a `list[int]`) raises when the item is not one.

use super::call::RenderedCall;
use super::*;
use crate::missing_elements::whole_local;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use smelt_hir::PyArithmeticOp;
use smelt_hir::{BinOp, DictProjectionOp, PyValueOp, SetBinaryOp, SetRelationOp};

/// The method of a dynamic value, or its operator, that does what `value` does
/// to a container, for the operations that need no typed item.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a table of the operations that need no typed item; every other one does"
)]
fn dynamic_form(value: &Rvalue) -> Option<Rvalue> {
    let absent = || Operand::Const(Constant::None);
    let bound = |bound: &Option<Operand>| bound.clone().unwrap_or_else(absent);
    let (receiver, method, args) = match value {
        Rvalue::ListConcat { left, right } => {
            return Some(operator(
                PyValueOp::Arithmetic(PyArithmeticOp::Add),
                left,
                right,
            ));
        }
        Rvalue::ListRepeat { list, count } => {
            return Some(operator(
                PyValueOp::Arithmetic(PyArithmeticOp::Mul),
                list,
                count,
            ));
        }
        Rvalue::ListInsert { list, index, item } => {
            (list, "insert", vec![index.clone(), item.clone()])
        }
        Rvalue::ListExtend { list, other } => (list, "extend", vec![other.clone()]),
        Rvalue::ListReverse { list } => (list, "reverse", vec![]),
        Rvalue::ListClear { list } => (list, "clear", vec![]),
        // A key takes an item of the list's own type.
        Rvalue::ListSort {
            list,
            key: None,
            reverse,
            ..
        } => {
            let (names, args) = if *reverse {
                (
                    vec!["reverse".to_owned()],
                    vec![Operand::Const(Constant::Bool(true))],
                )
            } else {
                (Vec::new(), Vec::new())
            };
            return Some(Rvalue::PyValueMethod {
                receiver: list.clone(),
                method: "sort".to_owned(),
                names,
                args,
            });
        }
        Rvalue::ListCopy { list } => (list, "copy", vec![]),
        Rvalue::ListReversed { list } => {
            let back = Operand::Const(Constant::PyInt("-1".to_owned()));
            (list, "__getitem__", vec![absent(), absent(), back])
        }
        Rvalue::ListSlice { list, start, end } => (
            list,
            "__getitem__",
            vec![bound(start), bound(end), absent()],
        ),
        Rvalue::PythonStepSlice {
            sequence,
            start,
            end,
            step,
        } => (
            sequence,
            "__getitem__",
            vec![bound(start), bound(end), step.clone()],
        ),
        Rvalue::DictCopy { dict: own } | Rvalue::SetCopy { set: own } => (own, "copy", vec![]),
        Rvalue::DictProjection { op, dict } => (dict, dict_view(*op)?, vec![]),
        Rvalue::DictUpdate { dict, other } => (dict, "update", vec![other.clone()]),
        Rvalue::DictSetDefault { dict, key, default } => {
            (dict, "setdefault", vec![key.clone(), default.clone()])
        }
        Rvalue::DictPop { dict, key, default } => (
            dict,
            "pop",
            std::iter::once(key).chain(default).cloned().collect(),
        ),
        Rvalue::DictPopItem { dict } => (dict, "popitem", vec![]),
        Rvalue::SetUpdate { op, set, other } => (set, set_update(*op), vec![other.clone()]),
        Rvalue::SetBinary { op, left, right } => (left, set_binary(*op), vec![right.clone()]),
        Rvalue::SetDisjoint { left, right } => (left, "isdisjoint", vec![right.clone()]),
        Rvalue::SetRelation {
            op: SetRelationOp::IsSubset,
            left,
            right,
        } => (left, "issubset", vec![right.clone()]),
        Rvalue::SetRelation {
            op: SetRelationOp::IsSuperset,
            left,
            right,
        } => (left, "issuperset", vec![right.clone()]),
        Rvalue::ListIndex {
            list,
            item,
            start,
            end,
            ..
        } => (
            list,
            "index",
            [Some(item), start.as_ref(), end.as_ref()]
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
        ),
        Rvalue::ListRemove { list, item } => (list, "remove", vec![item.clone()]),
        Rvalue::ListPop { list, .. } => (list, "pop", vec![]),
        Rvalue::PyListPopAt { list, index } => (list, "pop", vec![index.clone()]),
        Rvalue::PyListDeleteAt { list, index } => (list, "__delitem__", vec![index.clone()]),
        Rvalue::PythonSliceDelete {
            list,
            start,
            end,
            step,
        } => (
            list,
            "__delitem__",
            vec![bound(start), bound(end), bound(step)],
        ),
        Rvalue::PythonSliceAssign {
            list,
            start,
            end,
            step,
            items,
        } => (
            list,
            "__setitem__",
            vec![bound(start), bound(end), bound(step), items.clone()],
        ),
        _ => return None,
    };
    Some(Rvalue::PyValueMethod {
        receiver: receiver.clone(),
        method: method.to_owned(),
        names: Vec::new(),
        args,
    })
}

/// The method of a dictionary that answers its view `op`, if Python has one.
const fn dict_view(op: DictProjectionOp) -> Option<&'static str> {
    match op {
        DictProjectionOp::Keys => Some("keys"),
        DictProjectionOp::Values => Some("values"),
        DictProjectionOp::Entries => Some("items"),
        DictProjectionOp::FromEntries
        | DictProjectionOp::OwnKeys
        | DictProjectionOp::OwnNames
        | DictProjectionOp::ForInKeys
        | DictProjectionOp::Symbols => None,
    }
}

/// The method of a set that makes `op` of it and another.
const fn set_binary(op: SetBinaryOp) -> &'static str {
    match op {
        SetBinaryOp::Union => "union",
        SetBinaryOp::Intersection => "intersection",
        SetBinaryOp::Difference => "difference",
        SetBinaryOp::SymmetricDifference => "symmetric_difference",
    }
}

/// The method of a set that changes it to `op` of it and another.
const fn set_update(op: SetBinaryOp) -> &'static str {
    match op {
        SetBinaryOp::Union => "update",
        SetBinaryOp::Intersection => "intersection_update",
        SetBinaryOp::Difference => "difference_update",
        SetBinaryOp::SymmetricDifference => "symmetric_difference_update",
    }
}

/// The operator `op` of two dynamic values.
fn operator(op: PyValueOp, left: &Operand, right: &Operand) -> Rvalue {
    Rvalue::PyValueCall {
        op,
        left: left.clone(),
        right: right.clone(),
    }
}

/// Whether `value` can answer a list with the items of another, one of another
/// type included.
pub(crate) fn copies_items(value: &Rvalue) -> bool {
    sorted_copy(value).is_some() || dynamic_form(value).is_some()
}

/// The list `value` sorts a copy of by its items, and whether from the last one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a test for one operation; no other is it"
)]
fn sorted_copy(value: &Rvalue) -> Option<(&Operand, bool)> {
    match value {
        Rvalue::ListSorted {
            list,
            key: None,
            reverse,
        } => Some((list, *reverse)),
        _ => None,
    }
}

/// The method of a dynamic value that reads one item of a container, or takes
/// it out, as `value` does at the item's own type.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a table of the reads of one item; nothing else is one"
)]
fn dynamic_item(value: &Rvalue) -> Option<Rvalue> {
    let (receiver, method, args) = match value {
        Rvalue::PythonListRead {
            list: container,
            index: at,
        }
        | Rvalue::PythonSequenceRead {
            sequence: container,
            index: at,
        }
        | Rvalue::PythonDictRead {
            dict: container,
            key: at,
        } => (container, "__getitem__", vec![at.clone()]),
        Rvalue::DictGet { dict, key, default } => (
            dict,
            "get",
            std::iter::once(key).chain(default).cloned().collect(),
        ),
        Rvalue::DictPop { .. } | Rvalue::ListPop { .. } | Rvalue::PyListPopAt { .. } => {
            return dynamic_form(value);
        }
        _ => return None,
    };
    Some(Rvalue::PyValueMethod {
        receiver: receiver.clone(),
        method: method.to_owned(),
        names: Vec::new(),
        args,
    })
}

impl FunctionEmitter<'_> {
    /// The operation on a dynamic value that stands for `value`, an item read
    /// that can raise, where the destination takes any value.
    pub(super) fn dynamic_read_call(
        &self,
        value: &Rvalue,
        dest_ty: Option<TypeId>,
    ) -> Result<Option<Rvalue>, EmitError> {
        let is_dynamic = dest_ty.is_some_and(|ty| self.is_python_value(ty));
        if !is_dynamic || !self.context.demand().has(Need::PyWide) {
            return Ok(None);
        }
        let Some(read) = dynamic_item(value) else {
            return Ok(None);
        };
        let Rvalue::PyValueMethod { receiver, .. } = &read else {
            return Ok(None);
        };
        let container = self.operand_ty(receiver)?;
        // The typed read of a dictionary of any values gives each as it is.
        let answers_any = matches!(self.mir.types.get(container), Some(Type::Dict(_, held)) if self.is_python_value(*held));
        Ok((self.may_hold_strays(container) && !answers_any).then_some(read))
    }

    /// The text of `value`, an item read, where the destination takes any value.
    pub(super) fn dynamic_read_expr(
        &self,
        value: &Rvalue,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.is_python_value(dest_ty) || !self.context.demand().has(Need::PyWide) {
            return Ok(None);
        }
        if let Rvalue::CollectionAt {
            op,
            set,
            collection,
            index,
            unwritten,
        } = value
        {
            if !self.may_hold_strays(self.operand_ty(collection)?) {
                return Ok(None);
            }
            let typed = self.collection_at_expr(*op, *set, collection, index, *unwritten)?;
            let accessor = map::accessor_of(*op, *set, *unwritten);
            let (wide, entries) = if *set {
                ("wide_set", "members")
            } else {
                ("wide_dict", "entries")
            };
            return Ok(Some(RustExpr::chain(format!(
                "{collection}.{wide}().map_or_else(|| {typed}, |smelt_wide| smelt_wide.{entries}.{accessor}({index}).expect(\"a loop reads a position that holds an entry\"))",
                collection = self.operand_borrow_expr(collection)?.tight(),
                typed = Self::owned_python_value(&typed).tight(),
                index = self.operand_expr(index)?.tight()
            ))));
        }
        if let Rvalue::Use(Operand::Copy(Place::Index { base, index, .. })) = value {
            let list = self.operand_borrow_expr(&Operand::Copy(Place::Local(*base)))?;
            let is_list = matches!(self.mir.types.get(self.local_decl(*base)?.ty), Some(Type::List(item)) if !self.is_python_value(*item));
            if is_list && !list.is_plain_vec() {
                return Ok(Some(RustExpr::chain(format!(
                    "{}.dynamic_item({} as usize)",
                    list.tight(),
                    self.operand_expr(index)?.tight()
                ))));
            }
            return Ok(None);
        }
        let Some(read) = self.dynamic_read_call(value, Some(dest_ty))? else {
            return Ok(None);
        };
        let call = self.fallible_op_call(&read, None)?.text.into_call();
        Ok(Some(RustExpr::chain(format!(
            "{}.unwrap_or_else(|error| smelt_panic_throw(error))",
            call.tight()
        ))))
    }

    /// Whether `ty` is `Any`.
    fn is_python_value(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::PyValue))
    }

    /// Whether `container` is a list, dictionary or set with entries of a type,
    /// kept in one of the runtime's stores that take a value of another.
    fn may_hold_strays(&self, container: TypeId) -> bool {
        match self.mir.types.get(container) {
            Some(Type::List(item) | Type::Set(item)) => !self.is_python_value(*item),
            Some(Type::Dict(key, value)) => {
                (self.dict_uses_smelt_record(*key) || self.dict_uses_js_key_map(*key))
                    && !(self.is_python_value(*key) && self.is_python_value(*value))
            }
            _ => false,
        }
    }

    /// Opens an iteration of `for x in xs` over a list that may hold an item of
    /// another type, and answers whether `block` is the header of such a loop:
    ///
    /// ```text
    /// let Some(smelt_item) = xs.get_index(at) else { break };
    /// ```
    ///
    /// The length and the item each ask whether the list holds one, so a header
    /// that compares the length would ask twice per item.
    pub(super) fn open_item_walk(
        &self,
        block: &BasicBlock,
        out: &mut String,
    ) -> Result<bool, EmitError> {
        if !self.context.demand().has(Need::PyWide) {
            return Ok(false);
        }
        let Some((list, at)) = self.walked_list(block)? else {
            return Ok(false);
        };
        let list_text = self.local_value(list)?;
        if list_text.is_plain_vec() {
            return Ok(false);
        }
        out.push_str(&format!(
            "    let Some(smelt_item) = {}.get_index({}) else {{ break }};\n",
            list_text.tight(),
            self.local_value(at)?.delimited()
        ));
        self.flow.walk_item(Some((list, at)));
        Ok(true)
    }

    /// The list and the index of a loop whose header `block` only asks whether
    /// the index is below the length, and whose body reads that item first.
    fn walked_list(&self, block: &BasicBlock) -> Result<Option<(LocalId, LocalId)>, EmitError> {
        let (
            [
                Statement::Assign {
                    dest: length,
                    value: Rvalue::Len { operand: walked },
                },
                Statement::Assign {
                    dest: is_below,
                    value:
                        Rvalue::Binary {
                            op: BinOp::Lt,
                            lhs,
                            rhs,
                        },
                },
            ],
            Some(Terminator::Switch {
                cond, then_block, ..
            }),
        ) = (block.statements.as_slice(), &block.terminator)
        else {
            return Ok(None);
        };
        let first = self.block(*then_block)?.statements.first();
        let Some(Statement::Assign {
            dest: item,
            value:
                Rvalue::Use(
                    Operand::Copy(Place::Index { base, index, .. })
                    | Operand::Move(Place::Index { base, index, .. }),
                ),
            ..
        }) = first
        else {
            return Ok(None);
        };
        let Some(at) = whole_local(index) else {
            return Ok(None);
        };
        let body = self.function.body();
        let is_walk = whole_local(walked) == Some(*base)
            && whole_local(lhs) == Some(at)
            && whole_local(rhs) == Some(*length)
            && whole_local(cond) == Some(*is_below)
            && matches!(self.mir.types.get(self.local_decl(at)?.ty), Some(Type::FixedInt(_)))
            // An item only shown is read as the dynamic value it may be.
            && self.mir.types.get(self.local_decl(*base)?.ty) == Some(&Type::List(self.local_decl(*item)?.ty))
            && body.read_count(*length) == 1
            && body.read_count(*is_below) == 1;
        Ok(is_walk.then_some((*base, at)))
    }

    /// `typed`, the text of `value`, for a list that holds only its own type,
    /// and the dynamic value's method for one that does not.
    pub(super) fn answer_strayed(
        &self,
        value: &Rvalue,
        typed: RustExpr,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some((strayed, call)) = self.strayed_call(value)? else {
            return Ok(typed);
        };
        let raised = format!(
            "{}.unwrap_or_else(|error| smelt_panic_throw(error))",
            call.tight()
        );
        let answer = match self.mir.types.get(dest_ty) {
            Some(Type::List(_)) => format!("smelt_py_list_with(&{raised})"),
            Some(Type::Dict(..) | Type::Set(_)) => format!("smelt_py_shared_with(&{raised})"),
            Some(Type::None(_)) => format!("drop({raised})"),
            _ => format!(
                "smelt_py_value_read(&{raised}).unwrap_or_else(|error| smelt_panic_throw(error))"
            ),
        };
        Ok(RustExpr::atom(format!(
            "if {strayed} {{ {answer} }} else {{ {typed} }}",
            typed = typed.delimited()
        )))
    }

    /// [`Self::answer_strayed`] for an operation that can raise, whose typed
    /// form answers a value of `source_ty`.
    pub(super) fn answer_strayed_call(
        &self,
        value: &Rvalue,
        typed: RenderedCall,
        source_ty: TypeId,
    ) -> Result<RenderedCall, EmitError> {
        let Some((strayed, call)) = self.strayed_call(value)? else {
            return Ok(typed);
        };
        let answered = match self.mir.types.get(source_ty) {
            Some(Type::List(_)) => ".map(|value| smelt_py_list_with(&value))",
            Some(Type::None(_)) => ".map(drop)",
            _ => ".and_then(|value| smelt_py_value_read(&value))",
        };
        let dynamic = call.tight();
        Ok(typed.map_call(|own| {
            format!(
                "(if {strayed} {{ {dynamic}{answered} }} else {{ {own} }})",
                own = own.delimited()
            )
        }))
    }

    /// The test for a container among the operands of `value` that holds a value of
    /// another type, and the call that then stands for it.
    fn strayed_call(&self, value: &Rvalue) -> Result<Option<(String, RustExpr)>, EmitError> {
        if !self.context.demand().has(Need::PyWide) {
            return Ok(None);
        }
        let call = if let Some((list, reverse)) = sorted_copy(value) {
            let any = self.type_id(Type::PyValue)?;
            RustExpr::chain(format!(
                "smelt_py_sorted(&{}, {reverse})",
                self.value_at_type(list, any)?.tight()
            ))
        } else if let Some(form) = dynamic_form(value) {
            self.fallible_op_call(&form, None)?.text.into_call()
        } else {
            return Ok(None);
        };
        let mut operands = Vec::new();
        value.reads(|operand| operands.push(operand.clone()));
        let mut tests = Vec::new();
        for operand in &operands {
            let text = self.operand_borrow_expr(operand)?;
            if self.may_hold_strays(self.operand_ty(operand)?) && !text.is_plain_vec() {
                tests.push(format!("{}.is_strayed()", text.tight()));
            }
        }
        if tests.is_empty() {
            return Ok(None);
        }
        Ok(Some((tests.join(" || "), call)))
    }
}
