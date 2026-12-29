//! Emission of the operations that can throw.
//!
//! MIR carries such an op as the callee of a call terminator (`Callee::Op`) so
//! its error reaches an enclosing `try`. Every op answers here, once, with both
//! things the call terminator asks for: the text of the call, whose propagating
//! `?` is what `emit_throwing_call_terminator` turns into the `Ok(Ok(v)) /
//! Ok(Err(e))` shape that binds the caught error, and the typed value the
//! adapter answers. Only the throw crosses the erased channel.

use crate::rust::RustExpr;
use smelt_hir::{Base64Op, PythonDivisionOp, Type, TypeId, UriTranscodeOp};
use smelt_mir::list_borrow::ElementBorrow;
use smelt_mir::{Operand, Rvalue};

use super::call::RenderedCall;
use super::{EmitError, FunctionEmitter};

/// How one fallible operation is called.
pub(super) struct FallibleOpCall {
    /// The rendered call.
    pub(super) text: RenderedCall,
    /// The type the call answers, before coercion to the destination.
    pub(super) source_ty: TypeId,
}

/// What `min(xs, key=f)` calls its key with ([`FunctionEmitter::python_extrema_key`]).
pub(super) struct ExtremaKey {
    /// The key, bound as `smelt_extrema_key`.
    pub(super) closure: String,
    /// The items, bound as `smelt_items`.
    pub(super) items: String,
    /// The pattern of one item, which binds `smelt_item`.
    pub(super) entry: &'static str,
    /// The iterator over `smelt_items`.
    pub(super) walk: &'static str,
    /// The call of the key with `smelt_item`.
    pub(super) call: String,
}

impl FunctionEmitter<'_> {
    /// The runtime function of a Python division over operands of `ty`.
    fn python_division_fn(
        &self,
        op: PythonDivisionOp,
        ty: TypeId,
    ) -> Result<&'static str, EmitError> {
        match (op, self.mir.types.get(ty)) {
            (PythonDivisionOp::FloorDiv, Some(Type::Int)) => Ok("smelt_py_floor_div_int"),
            (PythonDivisionOp::Mod, Some(Type::Int)) => Ok("smelt_py_mod_int"),
            (PythonDivisionOp::FloorDiv, Some(Type::Float)) => Ok("smelt_py_floor_div_float"),
            (PythonDivisionOp::Mod, Some(Type::Float)) => Ok("smelt_py_mod_float"),
            (PythonDivisionOp::TrueDiv, Some(Type::Float)) => Ok("smelt_py_true_div"),
            _ => Err(EmitError::new(
                "a Python division needs two ints or two floats",
            )),
        }
    }

    /// Renders Python's `d[k]`: the value, or a raised `KeyError`.
    fn python_dict_read_call(
        &self,
        dict: &Operand,
        key: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty)) = self.mir.types.get(dict_ty) else {
            return Err(EmitError::new("a Python dict read needs a dict"));
        };
        if self.is_untyped_key_of(key, *key_ty)? {
            let found = self.entry_of_untyped_key(dict, &RustExpr::path("smelt_key"), "get")?;
            return Ok((
                RenderedCall::propagating(RustExpr::atom(format!(
                    "{{ let smelt_key = {key}; {found}.ok_or_else(|| smelt_py_key_error(&smelt_key)) }}",
                    key = self.operand_expr(key)?.delimited(),
                    found = found.tight()
                ))),
                *value_ty,
            ));
        }
        let dict_text = self.operand_borrow_expr(dict)?;
        let cloned = if self.map_op_uses_smelt_record(dict_ty, *key_ty)
            || self.map_op_uses_js_key_map(dict_ty, *key_ty)
        {
            ""
        } else {
            ".cloned()"
        };
        let given = RustExpr::path("smelt_given");
        if let Some(exact) = self.exact_key_text(&given, self.operand_ty(key)?, *key_ty)? {
            return Ok((
                RenderedCall::propagating(RustExpr::atom(format!(
                    "{{ let smelt_given = &{given_text}; {exact}.and_then(|smelt_key| {dict_text}.get(&smelt_key){cloned}).ok_or_else(|| smelt_py_key_error(smelt_given)) }}",
                    given_text = self.operand_borrow_expr(key)?.tight(),
                    dict_text = dict_text.tight(),
                ))),
                *value_ty,
            ));
        }
        let key_text = self.dict_key_reference_expr(key, *key_ty)?;
        // A key that is made for this read, converted to the dict's own type or
        // a function's handle, is made once, for the read and for the error.
        if self.operand_ty(key)? != *key_ty
            || matches!(self.mir.types.get(*key_ty), Some(Type::Function(_)))
        {
            return Ok((
                RenderedCall::propagating(RustExpr::atom(format!(
                    "{{ let smelt_key{key_type} = {key_text}; {dict_text}.get(smelt_key){cloned}.ok_or_else(|| smelt_py_key_error({raised})) }}",
                    key_type = self.held_key_type("&", *key_ty)?,
                    key_text = key_text.delimited(),
                    dict_text = dict_text.tight(),
                    raised = self.raised_key_text(&RustExpr::path("smelt_key"), *key_ty)?,
                ))),
                *value_ty,
            ));
        }
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{dict_text}.get({key_text}){cloned}.ok_or_else(|| smelt_py_key_error({raised}))",
                dict_text = dict_text.tight(),
                key_text = key_text.delimited(),
                raised = self.raised_key_text(&key_text, *key_ty)?
            ))),
            *value_ty,
        ))
    }

    /// The key of type `target` equal to `given`, a reference to a value of
    /// type `source`, as an `Option`: `None` when no `target` equals it, as no
    /// `float` equals `2**53 + 1`. Answers nothing where a conversion of the
    /// value cannot change it.
    fn exact_key_text(
        &self,
        given: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<String>, EmitError> {
        if source == target {
            return Ok(None);
        }
        let item = RustExpr::path("smelt_item");
        let types = &self.mir.types;
        match (types.get(source), types.get(target)) {
            (Some(Type::Bool), Some(Type::Float)) => {
                Ok(Some(format!("Some(f64::from(*{}))", given.tight())))
            }
            (Some(Type::PyInt), Some(Type::Float)) => {
                Ok(Some(format!("{}.exact_f64()", given.tight())))
            }
            (Some(Type::Tuple(parts)), Some(Type::Tuple(slots))) if parts.len() == slots.len() => {
                let mut any_exact = false;
                let mut keys = String::new();
                for (index, (part, slot)) in parts.iter().zip(slots).enumerate() {
                    let place = format!("{}.{index}", given.tight());
                    let borrowed = RustExpr::atom(format!("(&{place})"));
                    if let Some(exact) = self.exact_key_text(&borrowed, *part, *slot)? {
                        any_exact = true;
                        keys.push_str(&format!("{exact}?, "));
                    } else {
                        let owned = RustExpr::chain(format!("{place}.clone()"));
                        let converted =
                            self.rendered_at_type(&owned, *part, *slot, &self.render_scope())?;
                        keys.push_str(&format!("{}, ", converted.delimited()));
                    }
                }
                Ok(any_exact.then(|| format!("(|| Some(({})))()", keys.trim_end())))
            }
            (Some(Type::Optional(inner, _)), Some(Type::Optional(slot, _))) => {
                Ok(self.exact_key_text(&item, *inner, *slot)?.map(|exact| {
                    format!(
                        "(match {} {{ Some(smelt_item) => {exact}.map(Some), None => Some(None) }})",
                        given.tight()
                    )
                }))
            }
            (Some(Type::Union(arms)), Some(Type::Float)) => {
                let mut branches = Vec::with_capacity(arms.len());
                for (index, arm) in arms.iter().enumerate() {
                    let exact = if *arm == target {
                        "Some(*smelt_item)".to_owned()
                    } else if let Some(exact) = self.exact_key_text(&item, *arm, target)? {
                        exact
                    } else {
                        return Ok(None);
                    };
                    branches.push(format!(
                        "{}::M{index}(smelt_item) => {exact}",
                        self.union_name(source)
                    ));
                }
                Ok(Some(format!(
                    "(match {} {{ {} }})",
                    given.tight(),
                    branches.join(", ")
                )))
            }
            _ => Ok(None),
        }
    }

    /// The argument of the `KeyError` a missing key raises: `reference`, a
    /// reference to the key, for one of a type parameter the text its type
    /// argument writes, or for a function, which has no text of its own at run
    /// time, what `repr` says of its identity.
    pub(super) fn raised_key_text(
        &self,
        reference: &RustExpr,
        key_ty: TypeId,
    ) -> Result<String, EmitError> {
        if self.text_needs_type_argument(key_ty) {
            return Ok(format!(
                "&({reference}).smelt_exception_arg()",
                reference = reference.delimited()
            ));
        }
        if !matches!(self.mir.types.get(key_ty), Some(Type::Function(_))) {
            return Ok(reference.delimited().to_owned());
        }
        Ok(format!(
            "&{{ let smelt_repr = format!(\"<function at {{:#x}}>\", {key}); SmeltPyExceptionArg {{ text: smelt_repr.clone(), repr: smelt_repr }} }}",
            key = self.function_reference_key(reference, key_ty)?
        ))
    }

    /// The annotation of a key that is held before the dict is asked for it,
    /// with `reference` before its type. A function's handle is made as the
    /// closure it holds, so only its binding names the dict's own type.
    fn held_key_type(&self, reference: &str, key_ty: TypeId) -> Result<String, EmitError> {
        if !matches!(self.mir.types.get(key_ty), Some(Type::Function(_))) {
            return Ok(String::new());
        }
        Ok(format!(": {reference}{}", self.rendered_type(key_ty)?))
    }

    /// The mutable place a dict-mutating fallible op works on.
    fn dict_receiver_text(&self, dict: &Operand) -> Result<RustExpr, EmitError> {
        self.assignment_place_expr(Self::changed_dict_place(dict)?)
    }

    /// Renders Python's `d.pop(k)` with no default: the value, or a raised
    /// `KeyError` whose one argument is the key.
    fn python_dict_pop_call(
        &self,
        dict: &Operand,
        key: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty) | Type::JsMap(key_ty, value_ty)) =
            self.mir.types.get(dict_ty)
        else {
            return Err(EmitError::new("dict pop receiver must be a dict"));
        };
        let remove = self.dict_remove_method(dict_ty, *key_ty);
        if self.is_untyped_key_of(key, *key_ty)? {
            let removed = self.entry_of_untyped_key(dict, &RustExpr::path("smelt_key"), remove)?;
            return Ok((
                RenderedCall::propagating(RustExpr::atom(format!(
                    "{{ let smelt_key = {key}; {removed}.ok_or_else(|| smelt_py_key_error(&smelt_key)) }}",
                    key = self.operand_expr(key)?.delimited(),
                    removed = removed.tight()
                ))),
                *value_ty,
            ));
        }
        let dict_text = self.dict_receiver_text(dict)?;
        let key_text = if matches!(self.mir.types.get(*key_ty), Some(Type::Function(_))) {
            // A function key is a shared handle of the dict's callable type.
            self.value_at_type(key, *key_ty)?
        } else {
            self.operand_expr(key)?
        };
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{{ let smelt_key{key_type} = {key_text}; {dict_text}.{remove}(&smelt_key).ok_or_else(|| smelt_py_key_error({raised})) }}",
                key_type = self.held_key_type("", *key_ty)?,
                key_text = key_text.delimited(),
                dict_text = dict_text.tight(),
                raised = self.raised_key_text(&RustExpr::loose("&smelt_key"), *key_ty)?
            ))),
            *value_ty,
        ))
    }

    /// Renders Python's `d.popitem()`: the last-inserted `(key, value)` pair,
    /// or a raised `KeyError` on an empty dict.
    fn python_dict_popitem_call(
        &self,
        dict: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let dict_ty = self.operand_ty(dict)?;
        let Some(Type::Dict(key_ty, value_ty)) = self.mir.types.get(dict_ty) else {
            return Err(EmitError::new("dict popitem receiver must be a dict"));
        };
        let pop = if smelt_mir::shared_storage::dict_renders_as_index_map(&self.mir.types, *key_ty)
        {
            "pop"
        } else {
            "pop_last"
        };
        let dict_text = self.dict_receiver_text(dict)?;
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{dict_text}.{pop}().ok_or_else(|| smelt_py_key_error(&\"popitem(): dictionary is empty\".to_owned()))",
                dict_text = dict_text.tight()
            ))),
            self.type_id(Type::Tuple(vec![*key_ty, *value_ty]))?,
        ))
    }

    /// Renders Python's `xs.pop()`: the last item, or a raised `IndexError`
    /// on an empty list.
    fn python_list_pop_call(&self, list: &Operand) -> Result<(RenderedCall, TypeId), EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("a Python list pop needs a list"));
        };
        let list_text = self.operand_borrow_expr(list)?;
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{list_text}.borrow_mut().pop().ok_or_else(|| smelt_py_index_error(\"pop from empty list\"))",
                list_text = list_text.tight()
            ))),
            *item_ty,
        ))
    }

    /// Renders Python's `xs.pop(i)`: the item at `i` (negative from the end),
    /// removed, or `IndexError` with `CPython`'s message for an empty list or
    /// a position out of range.
    fn python_list_pop_at_call(
        &self,
        list: &Operand,
        index: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("a Python list pop needs a list"));
        };
        let list_text = self.operand_borrow_expr(list)?;
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{{ let smelt_index: i64 = {index}; let smelt_list = &{list_text}; let mut smelt_items = smelt_list.borrow_mut(); let smelt_len = i64::try_from(smelt_items.len()).unwrap_or(i64::MAX); let smelt_at = if smelt_index < 0 {{ smelt_index.saturating_add(smelt_len) }} else {{ smelt_index }}; if smelt_len == 0 {{ Err(smelt_py_index_error(\"pop from empty list\")) }} else {{ usize::try_from(smelt_at).ok().filter(|smelt_at| *smelt_at < smelt_items.len()).map(|smelt_at| smelt_items.remove(smelt_at)).ok_or_else(|| smelt_py_index_error(\"pop index out of range\")) }} }}",
                index = self.operand_expr(index)?.delimited(),
                list_text = list_text.tight()
            ))),
            *item_ty,
        ))
    }

    /// Renders Python's `del xs[i]`: removes the item at `i` (negative from
    /// the end) in place, or raises `CPython`'s `IndexError("list assignment
    /// index out of range")` when `i` is outside the list, an empty list
    /// included.
    fn python_list_delete_at_expr(
        &self,
        list: &Operand,
        index: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let list_text = self.operand_borrow_expr(list)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_index: i64 = {index}; let smelt_list = &{list_text}; let mut smelt_items = smelt_list.borrow_mut(); let smelt_len = i64::try_from(smelt_items.len()).unwrap_or(i64::MAX); let smelt_at = if smelt_index < 0 {{ smelt_index.saturating_add(smelt_len) }} else {{ smelt_index }}; usize::try_from(smelt_at).ok().filter(|smelt_at| *smelt_at < smelt_items.len()).map(|smelt_at| {{ smelt_items.remove(smelt_at); }}).ok_or_else(|| smelt_py_index_error(\"list assignment index out of range\")) }}",
            index = self.operand_expr(index)?.delimited(),
            list_text = list_text.tight()
        )))
    }

    /// Renders Python's `xs[i]` on a list or a string: a negative index counts
    /// from the end (a string's in code points), and an index past either end
    /// raises `IndexError`.
    fn python_sequence_read_call(
        &self,
        sequence: &Operand,
        index: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let sequence_ty = self.operand_ty(sequence)?;
        let index_text = self.operand_expr(index)?;
        let sequence_text = self.operand_borrow_expr(sequence)?;
        let position = "let smelt_normalized = if smelt_index < 0 { smelt_len + smelt_index } else { smelt_index }; usize::try_from(smelt_normalized).ok()";
        match self.mir.types.get(sequence_ty) {
            Some(Type::List(item_ty)) => Ok((
                RenderedCall::propagating(RustExpr::atom(format!(
                    "{{ let smelt_index: i64 = {index_text}; let smelt_list = &{sequence_text}; let smelt_items = smelt_list.borrow(); let smelt_len = smelt_items.len() as i64; {position}.and_then(|smelt_at| smelt_items.get(smelt_at).cloned()).ok_or_else(|| smelt_py_index_error(\"list index out of range\")) }}",
                    index_text = index_text.delimited(),
                    sequence_text = sequence_text.tight()
                ))),
                *item_ty,
            )),
            Some(Type::PyStr) => Ok((
                RenderedCall::propagating(RustExpr::chain(format!(
                    "smelt_py_str_item(&{sequence_text}, {index_text})",
                    index_text = index_text.delimited(),
                    sequence_text = sequence_text.tight()
                ))),
                sequence_ty,
            )),
            _ => Err(EmitError::new(
                "a Python sequence read needs a list or a string",
            )),
        }
    }

    /// Renders Python's `min(xs)` / `max(xs)` over a list: a left fold that
    /// replaces the running extremum only when an item compares strictly
    /// less (greater), so the first of equal items wins and a NaN compares as
    /// `CPython` compares it; an empty list raises `ValueError` with
    /// `CPython`'s message.
    ///
    /// With a key, the items are copied out of the list first (the key may
    /// touch the list), the key runs once per item in list order, and the
    /// running extremum is replaced only when an item's key compares strictly
    /// less (greater) than the best key so far, as `CPython`'s `min_max`
    /// does. A raising key re-raises through the panic route a raising
    /// `sorted` key uses ([`Self::py_sort_call`]).
    fn python_list_extrema_call(
        &self,
        op: smelt_hir::NumericExtremaOp,
        list: &Operand,
        key: Option<&Operand>,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        if let Some(key_operand) = key {
            return self.python_list_extrema_by_key(op, list, key_operand);
        }
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("a Python min()/max() needs a list"));
        };
        let (comparison, name) = match op {
            smelt_hir::NumericExtremaOp::Min => ("<", "min"),
            smelt_hir::NumericExtremaOp::Max => (">", "max"),
        };
        let list_text = self.operand_borrow_expr(list)?;
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{{ let smelt_list = &{list_text}; let smelt_items = smelt_list.borrow(); smelt_items.iter().cloned().reduce(|smelt_best, smelt_item| if smelt_item {comparison} smelt_best {{ smelt_item }} else {{ smelt_best }}).ok_or_else(|| smelt_py_value_error(\"{name}() iterable argument is empty\")) }}",
                list_text = list_text.tight()
            ))),
            *item_ty,
        ))
    }

    /// Renders `min(xs, key=f)` / `max(xs, key=f)`; see
    /// [`Self::python_list_extrema_call`].
    fn python_list_extrema_by_key(
        &self,
        op: smelt_hir::NumericExtremaOp,
        list: &Operand,
        key: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(&Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("a Python min()/max() needs a list"));
        };
        let (comparison, name) = match op {
            smelt_hir::NumericExtremaOp::Min => ("<", "min"),
            smelt_hir::NumericExtremaOp::Max => (">", "max"),
        };
        let extrema_key = self.python_extrema_key(list, key, item_ty)?;
        Ok((
            RenderedCall::propagating(RustExpr::atom(format!(
                "{{ let mut smelt_extrema_key = {closure}; let smelt_items = {items}; let mut smelt_best = None; for {entry} in {walk} {{ let smelt_item_key = {call}; match &smelt_best {{ Some((smelt_best_key, _)) if !(smelt_item_key {comparison} *smelt_best_key) => {{}} _ => smelt_best = Some((smelt_item_key, smelt_item)), }} }} smelt_best.map(|(_, smelt_item)| smelt_item).ok_or_else(|| smelt_py_value_error(\"{name}() iterable argument is empty\")) }}",
                closure = extrema_key.closure,
                items = extrema_key.items,
                entry = extrema_key.entry,
                walk = extrema_key.walk.trim_end_matches(".into_iter()"),
                call = extrema_key.call,
            ))),
            item_ty,
        ))
    }

    /// The pieces of `min(xs, key=f)` that call the key once per item.
    pub(super) fn python_extrema_key(
        &self,
        list: &Operand,
        key: &Operand,
        item_ty: TypeId,
    ) -> Result<ExtremaKey, EmitError> {
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(key)?) else {
            return Err(EmitError::new("a min()/max() key must be a closure"));
        };
        let unwrap_throw = if function_ty.may_throw {
            ".unwrap_or_else(|error: Box<dyn ::std::error::Error>| smelt_panic_throw(error))"
        } else {
            ""
        };
        let param_ty = function_ty.params.first().copied().unwrap_or(item_ty);
        // A closure whose ABI takes the item by shared reference borrows the
        // owned item; any other gets its own copy at the parameter's type.
        let item_arg = if param_ty == item_ty
            && self.callback_param_is_shared_reference(function_ty, 0, param_ty)
        {
            RustExpr::atom("&smelt_item")
        } else {
            self.rendered_at_type(
                &RustExpr::path("smelt_item").cloned_value(),
                item_ty,
                param_ty,
                &self.render_scope(),
            )?
        };
        // `max` reads the list as it goes, so a key that changes it changes
        // what is still to come.
        let (items, entry, walk) = match self.walk_borrow(list, key) {
            ElementBorrow::Hold => (
                super::list_read_expr(&self.operand_borrow_expr(list)?).cloned_value(),
                "smelt_item",
                "smelt_items.into_iter()",
            ),
            ElementBorrow::Release => (
                self.operand_expr(list)?,
                "(_, smelt_item)",
                "smelt_items.iterate_entries()",
            ),
        };
        Ok(ExtremaKey {
            closure: self.called_callback_expr(key)?.delimited().to_owned(),
            items: items.tight().to_string(),
            entry,
            walk,
            call: format!(
                "(smelt_extrema_key)({}){unwrap_throw}",
                item_arg.delimited()
            ),
        })
    }

    /// Renders Python's `del xs[start:end:step]`: the positions
    /// `smelt_py_slice_positions` picks (`slice.indices`, then its `range`;
    /// a zero step is its `ValueError`) are removed from the shared list in
    /// place, so every alias sees the shorter list.
    fn python_slice_delete_expr(
        &self,
        list: &Operand,
        start: Option<&Operand>,
        end: Option<&Operand>,
        step: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let bound = |slot: Option<&Operand>| -> Result<String, EmitError> {
            Ok(match slot {
                Some(bound_operand) => format!(
                    "Some({} as i64)",
                    self.operand_expr(bound_operand)?.as_cast_operand()
                ),
                None => "None".to_owned(),
            })
        };
        let step_text = match step {
            Some(step_operand) => format!(
                "{} as i64",
                self.operand_expr(step_operand)?.as_cast_operand()
            ),
            None => "1_i64".to_owned(),
        };
        let list_text = self.operand_borrow_expr(list)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_list = &{list_text}; let smelt_len = smelt_list.borrow().len(); smelt_py_slice_positions(smelt_len, {start}, {end}, {step_text}).map(|smelt_at| {{ let mut smelt_drop = vec![false; smelt_len]; for smelt_index in smelt_at {{ smelt_drop[smelt_index] = true; }} let mut smelt_position = 0_usize; smelt_list.borrow_mut().retain(|_| {{ let smelt_keep = !smelt_drop[smelt_position]; smelt_position += 1; smelt_keep }}); }}) }}",
            list_text = list_text.tight(),
            start = bound(start)?,
            end = bound(end)?,
        )))
    }

    /// Renders Python's `xs[start:end:step] = items`
    /// (`smelt_py_slice_assign`): the replacement items are copied out of their
    /// list before the target is borrowed, so `xs[1:2] = xs` reads `xs` as it
    /// was.
    fn python_slice_assign_expr(
        &self,
        list: &Operand,
        start: Option<&Operand>,
        end: Option<&Operand>,
        step: Option<&Operand>,
        items: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let bound = |slot: Option<&Operand>| -> Result<String, EmitError> {
            Ok(match slot {
                Some(bound_operand) => format!(
                    "Some({} as i64)",
                    self.operand_expr(bound_operand)?.as_cast_operand()
                ),
                None => "None".to_owned(),
            })
        };
        let list_text = self.operand_borrow_expr(list)?;
        let items_text = self.operand_borrow_expr(items)?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_items = {items_text}.borrow().clone(); smelt_py_slice_assign(&mut {list_text}.borrow_mut(), {start}, {end}, {step}, smelt_items) }}",
            items_text = items_text.tight(),
            list_text = list_text.tight(),
            start = bound(start)?,
            end = bound(end)?,
            step = bound(step)?,
        )))
    }

    /// Renders Python's `xs[start:end:step]` on a list or a string: the
    /// elements (code points) at the positions `smelt_py_slice_positions`
    /// picks.
    fn python_step_slice_call(
        &self,
        sequence: &Operand,
        start: Option<&Operand>,
        end: Option<&Operand>,
        step: &Operand,
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let sequence_ty = self.operand_ty(sequence)?;
        let bound = |operand: Option<&Operand>| -> Result<String, EmitError> {
            Ok(match operand {
                Some(operand) => format!(
                    "Some({} as i64)",
                    self.operand_expr(operand)?.as_cast_operand()
                ),
                None => "None".to_owned(),
            })
        };
        let (start_text, end_text) = (bound(start)?, bound(end)?);
        let step_text = self.operand_expr(step)?;
        let sequence_text = self.operand_borrow_expr(sequence)?;
        let text = match self.mir.types.get(sequence_ty) {
            Some(Type::List(_)) => format!(
                "{{ let smelt_list = &{sequence_text}; let smelt_items = smelt_list.borrow(); smelt_py_slice_positions(smelt_items.len(), {start_text}, {end_text}, {step_text} as i64).map(|smelt_at| SmeltList::from(smelt_at.into_iter().filter_map(|smelt_index| smelt_items.get(smelt_index).cloned()).collect::<Vec<_>>())) }}",
                sequence_text = sequence_text.tight(),
                step_text = step_text.as_cast_operand()
            ),
            Some(Type::PyStr) => format!(
                "{{ let smelt_chars = {sequence_text}.chars().collect::<Vec<char>>(); smelt_py_slice_positions(smelt_chars.len(), {start_text}, {end_text}, {step_text} as i64).map(|smelt_at| smelt_at.into_iter().filter_map(|smelt_index| smelt_chars.get(smelt_index)).collect::<String>()) }}",
                sequence_text = sequence_text.tight(),
                step_text = step_text.as_cast_operand()
            ),
            _ => {
                return Err(EmitError::new(
                    "a Python step slice needs a list or a string",
                ));
            }
        };
        Ok((RenderedCall::propagating(RustExpr::atom(text)), sequence_ty))
    }

    /// Renders a Python division whose divisor is a nonzero constant.
    pub(super) fn python_division_expr(
        &self,
        op: PythonDivisionOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let divide = self.python_division_fn(op, self.operand_ty(lhs)?)?;
        Ok(RustExpr::atom(divide).postfix(format!(
            "({}, {})",
            self.operand_expr(lhs)?.delimited(),
            self.operand_expr(rhs)?.delimited()
        )))
    }

    /// Renders the call of a fallible operation and states what it answers.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "dispatch over the fallible subset of `Rvalue` (`Rvalue::is_fallible`); a non-fallible rvalue reaching here is an internal error, reported by the catch-all"
    )]
    pub(super) fn fallible_op_call(
        &self,
        op: &Rvalue,
        dest_ty: Option<TypeId>,
    ) -> Result<FallibleOpCall, EmitError> {
        if let Some(read) = self.dynamic_read_call(op, dest_ty)? {
            return self.fallible_op_call(&read, None);
        }
        let mut args = Vec::new();
        op.reads(|operand| args.push(operand.clone()));
        let (text, source_ty) = match op {
            Rvalue::JsonParse { target, .. } => self.json_parse_call(*target, &args)?,
            Rvalue::PythonDivision { op, lhs, rhs, .. } => {
                let source_ty = self.operand_ty(lhs)?;
                let divide = self.python_division_fn(*op, source_ty)?;
                let lhs = self.operand_expr(lhs)?;
                let rhs = self.operand_expr(rhs)?;
                (
                    RenderedCall::propagating(RustExpr::atom(format!(
                        "smelt_py_checked_division({lhs}, {rhs}, {divide})",
                        lhs = lhs.delimited(),
                        rhs = rhs.delimited()
                    ))),
                    source_ty,
                )
            }
            // A typed clone of a value that can hold a function: its
            // `DataCloneError` propagates (`structured_clone`).
            Rvalue::StructuredClone { operand, .. } => (
                RenderedCall::propagating(self.typed_structured_clone_expr(operand, true)?),
                self.operand_ty(operand)?,
            ),
            Rvalue::InstanceOf {
                value,
                class,
                rebound: true,
            } => (
                self.rebound_instance_of_call(value, *class)?,
                self.type_id(Type::Bool)?,
            ),
            Rvalue::TypedArrayNew {
                class_name,
                args: view_args,
                checked: true,
            } => (
                self.typed_array_view_call(class_name, view_args)?,
                dest_ty.ok_or_else(|| {
                    EmitError::new("internal: a typed-array view needs its destination type")
                })?,
            ),
            Rvalue::PythonDictRead { dict, key } => self.python_dict_read_call(dict, key)?,
            Rvalue::PyValueRead { value, target, .. } => (
                RenderedCall::propagating(self.python_value_read_text(
                    &self.operand_borrow_expr(value)?,
                    self.operand_ty(value)?,
                    *target,
                )?),
                *target,
            ),
            Rvalue::PyValueCall {
                op: operator,
                left,
                right,
            } => (
                self.python_value_call(*operator, left, right, dest_ty)?,
                match dest_ty {
                    Some(ty) if self.is_lifted_type_param(ty) => ty,
                    _ if operator.is_ordering() => self.type_id(Type::Bool)?,
                    _ => self.type_id(Type::PyValue)?,
                },
            ),
            Rvalue::PySorted { list, key, reverse } => {
                self.python_sorted_call(list, key.as_ref(), *reverse)?
            }
            Rvalue::PyListSort { list, key, reverse } => (
                self.python_list_sort_call(list, key.as_ref(), *reverse)?,
                self.type_id(Type::UNDEFINED)?,
            ),
            Rvalue::PyExtremum {
                op: extremum,
                list,
                key,
            } => self.python_extremum_call(*extremum, list, key.as_ref())?,
            Rvalue::PyValueMeasured { measure, value } => (
                self.python_measure_call(*measure, value)?,
                self.type_id(match measure {
                    smelt_hir::PyValueMeasure::Len => Type::PyInt,
                    smelt_hir::PyValueMeasure::Abs
                    | smelt_hir::PyValueMeasure::Neg
                    | smelt_hir::PyValueMeasure::Pos
                    | smelt_hir::PyValueMeasure::Invert => Type::PyValue,
                })?,
            ),
            Rvalue::PyValueMethod {
                receiver,
                method,
                names,
                args: method_args,
            } => (
                self.python_method_call(receiver, method, names, method_args)?,
                self.type_id(Type::PyValue)?,
            ),
            Rvalue::PyValueContains { value, item } => (
                RenderedCall::propagating(RustExpr::chain(format!(
                    "smelt_py_contains(&{}, &{})",
                    self.python_operand(value)?.tight(),
                    self.python_operand(item)?.tight()
                ))),
                self.type_id(Type::Bool)?,
            ),
            Rvalue::PyValueUnpack { value, count } => self.python_value_unpack(value, *count)?,
            Rvalue::PyValueIterate { value } => {
                let call = format!("smelt_py_iterate(&{})", self.python_operand(value)?.tight());
                (
                    RenderedCall::propagating(RustExpr::chain(call)),
                    dest_ty.map_or_else(|| self.type_id(Type::PyValue), Ok)?,
                )
            }
            Rvalue::BindingCheck { binding, unbound } => {
                self.binding_check_call(binding, *unbound)?
            }
            Rvalue::ListCheck { list } => self.list_check_call(list)?,
            Rvalue::PropertyWriteCheck { receiver, key } => {
                let key_text = self
                    .property_key_to_string_expr(&self.operand_expr(key)?, self.operand_ty(key)?)?;
                let receiver_text = self.operand_borrow_expr(receiver)?;
                (
                    RenderedCall::plain(RustExpr::atom(format!(
                        "smelt_check_property_write(&{receiver_text}, {key_text})",
                        receiver_text = receiver_text.tight(),
                        key_text = key_text.delimited()
                    ))),
                    self.none_ty,
                )
            }
            Rvalue::PropertyReadCheck { read } => (
                RenderedCall::plain(RustExpr::atom(format!(
                    "drop({})",
                    self.operand_expr(read)?.delimited()
                ))),
                self.none_ty,
            ),
            Rvalue::PropertyReadAt {
                read,
                field,
                target,
            } => (
                RenderedCall::plain(self.property_read_at(read, *field, *target)?),
                *target,
            ),
            Rvalue::PythonUnpack {
                items,
                count,
                counted,
            } => self.python_unpack(items, *count, *counted)?,
            Rvalue::PythonListRead { list, index } => {
                let list_ty = self.operand_ty(list)?;
                let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
                    return Err(EmitError::new("a Python list read needs a list"));
                };
                let list_text = self.operand_borrow_expr(list)?;
                let index_text = self.operand_expr(index)?;
                (
                    RenderedCall::propagating(RustExpr::atom(format!(
                        "smelt_py_list_read(&{list_text}, {index_text})",
                        list_text = list_text.tight(),
                        index_text = index_text.delimited()
                    ))),
                    *item_ty,
                )
            }
            Rvalue::DictPop {
                dict,
                key,
                default: None,
            } => self.python_dict_pop_call(dict, key)?,
            Rvalue::SetRemove {
                op: smelt_hir::SetRemoveOp::Remove,
                set,
                item,
            } => (
                self.python_set_remove_call(set, item)?,
                self.type_id(Type::UNDEFINED)?,
            ),
            Rvalue::DictPopItem { dict } => self.python_dict_popitem_call(dict)?,
            Rvalue::CheckedCollectionNext {
                set,
                collection,
                after,
                size,
                seen,
            } => (
                RenderedCall::propagating(
                    self.checked_collection_next_expr(*set, collection, after, size, seen)?,
                ),
                dest_ty.ok_or_else(|| {
                    EmitError::new("a step of a walk has a place for its position")
                })?,
            ),
            Rvalue::ListPop { list, .. } => self.python_list_pop_call(list)?,
            Rvalue::PyListPopAt { list, index } => self.python_list_pop_at_call(list, index)?,
            Rvalue::PyCallBinding {
                step,
                args: bound_args,
            } => (
                RenderedCall::propagating(self.py_call_binding_expr(step, bound_args)?),
                self.py_call_binding_answer(step, bound_args)?,
            ),
            Rvalue::PyParseArgs {
                parser,
                argv,
                values,
                error,
            } => (
                RenderedCall::propagating(self.py_parse_args_expr(
                    parser,
                    argv.as_ref(),
                    values,
                    error.as_ref(),
                )?),
                dest_ty.ok_or_else(|| EmitError::new("parsed arguments need a destination"))?,
            ),
            Rvalue::PyProcessRun {
                argv,
                check,
                output,
            } => {
                let mut words = Vec::with_capacity(argv.len());
                for word in argv {
                    let text = self.operand_borrow_expr(word)?;
                    words.push(
                        text.string_literal_token()
                            .map_or_else(|| format!("&{}", text.tight()), ToOwned::to_owned),
                    );
                }
                let (stream, result) = match output {
                    smelt_hir::PyProcessOutput::Inherit => ("None", self.none_ty),
                    smelt_hir::PyProcessOutput::Stdout => {
                        ("Some(false)", self.type_id(Type::PyStr)?)
                    }
                    smelt_hir::PyProcessOutput::Stderr => {
                        ("Some(true)", self.type_id(Type::PyStr)?)
                    }
                };
                let discard = if matches!(output, smelt_hir::PyProcessOutput::Inherit) {
                    ".map(::std::mem::drop)"
                } else {
                    ""
                };
                let command = format!(
                    "smelt_py_process_run(&[{}], {check}, {stream}){discard}",
                    words.join(", ")
                );
                (RenderedCall::propagating(RustExpr::atom(command)), result)
            }
            Rvalue::PyStdinRead => (
                RenderedCall::propagating(RustExpr::atom("smelt_py_stdin_read()")),
                self.type_id(Type::PyStr)?,
            ),
            Rvalue::PyPath {
                op: method,
                args: paths,
            } => (
                RenderedCall::propagating(self.py_path_expr(*method, paths)?),
                match method {
                    smelt_hir::PyPathOp::Mkdir { .. } | smelt_hir::PyPathOp::Unlink => self.none_ty,
                    smelt_hir::PyPathOp::FileWrite
                    | smelt_hir::PyPathOp::Write
                    | smelt_hir::PyPathOp::WriteBytes => self.type_id(Type::PyInt)?,
                    smelt_hir::PyPathOp::FileRead
                    | smelt_hir::PyPathOp::Read
                    | smelt_hir::PyPathOp::ReadLossy => self.type_id(Type::PyStr)?,
                    _ => dest_ty
                        .ok_or_else(|| EmitError::new("a path operation needs its result type"))?,
                },
            ),
            Rvalue::PyCollectionNew {
                ctor,
                args: ctor_args,
            } => {
                let (text, source_ty) = self.py_collection_new_expr(*ctor, ctor_args, dest_ty)?;
                (RenderedCall::propagating(text), source_ty)
            }
            Rvalue::PyCollectionOp {
                method,
                receiver,
                args: method_args,
            } => {
                let (text, source_ty) =
                    self.py_collection_op_expr(*method, receiver, method_args)?;
                (RenderedCall::propagating(text), source_ty)
            }
            Rvalue::PyListStoreAt { list, index } => (
                RenderedCall::propagating(RustExpr::chain(format!(
                    "smelt_py_store_at({}, {})",
                    self.operand_borrow_expr(list)?
                        .postfix(".len()")
                        .delimited(),
                    self.operand_expr(index)?.delimited()
                ))),
                self.type_id(Type::FixedInt(smelt_hir::IntWidth::Usize))?,
            ),
            Rvalue::PyListDeleteAt { list, index } => (
                RenderedCall::propagating(self.python_list_delete_at_expr(list, index)?),
                self.type_id(Type::UNDEFINED)?,
            ),
            Rvalue::PyFormat { value, spec } => self.py_format_call(value, &format!("{spec:?}"))?,
            Rvalue::PyFormatDynamic { value, spec } => self.py_format_call(
                value,
                &format!("&{}", self.operand_borrow_expr(spec)?.tight()),
            )?,
            Rvalue::ErasedPatternCall {
                method,
                receiver,
                pattern,
                callee,
            } => (
                RenderedCall::propagating(
                    self.erased_pattern_call_text(*method, receiver, pattern, callee)?,
                ),
                self.type_id(Type::Unknown)?,
            ),
            Rvalue::GlobalPattern { method, pattern } => (
                RenderedCall::propagating(self.global_pattern_expr(*method, pattern)?),
                self.operand_ty(pattern)?,
            ),
            Rvalue::ObjectIntegrityGuard {
                object,
                change,
                args: changed,
            } => self.integrity_guard_call(object, *change, changed)?,
            Rvalue::GeneratorCollect { generator, .. } => self.generator_collect_call(generator)?,
            Rvalue::GeneratorTake {
                generator, count, ..
            } => self.generator_take_call(generator, *count)?,
            Rvalue::GeneratorDelegate { generator } => {
                self.generator_delegate_call(generator, dest_ty)?
            }
            Rvalue::GeneratorNext {
                generator,
                value,
                kind,
                ..
            } => self.generator_next_call(generator, value.as_ref(), *kind)?,
            Rvalue::StaticDispatch {
                receiver,
                class,
                member,
                args: dispatch_args,
                type_args,
                ..
            } => self.static_dispatch_call(*receiver, *class, *member, dispatch_args, type_args)?,
            Rvalue::ListIndex { list, item } => (
                RenderedCall::propagating(self.list_index_expr(list, item)?),
                self.type_id(Type::Int)?,
            ),
            Rvalue::ListRemove { list, item } => (
                RenderedCall::propagating(self.list_remove_expr(list, item)?),
                self.type_id(Type::UNDEFINED)?,
            ),
            Rvalue::PythonSequenceRead { sequence, index } => {
                self.python_sequence_read_call(sequence, index)?
            }
            Rvalue::PythonStepSlice {
                sequence,
                start,
                end,
                step,
            } => self.python_step_slice_call(sequence, start.as_ref(), end.as_ref(), step)?,
            Rvalue::PythonSliceDelete {
                list,
                start,
                end,
                step,
            } => (
                RenderedCall::propagating(self.python_slice_delete_expr(
                    list,
                    start.as_ref(),
                    end.as_ref(),
                    step.as_ref(),
                )?),
                self.type_id(Type::UNDEFINED)?,
            ),
            Rvalue::PythonSliceAssign {
                list,
                start,
                end,
                step,
                items,
            } => (
                RenderedCall::propagating(self.python_slice_assign_expr(
                    list,
                    start.as_ref(),
                    end.as_ref(),
                    step.as_ref(),
                    items,
                )?),
                self.type_id(Type::UNDEFINED)?,
            ),
            Rvalue::PyJsonLoads { text } => {
                // The destination's own static type picks the decoder
                // (`SmeltPyJsonDecode`), so an `int` stays exact.
                let target = dest_ty
                    .ok_or_else(|| EmitError::new("json.loads() needs a typed destination"))?;
                let rust_ty = self.rendered_type(target)?;
                let text_expr = self.operand_borrow_expr(text)?;
                (
                    RenderedCall::propagating(RustExpr::atom(format!(
                        "smelt_py_json_loads::<{rust_ty}>(&{text})",
                        text = text_expr.tight()
                    ))),
                    target,
                )
            }
            Rvalue::PythonListExtrema {
                op: extremum,
                list,
                key,
            } => self.python_list_extrema_call(*extremum, list, key.as_ref())?,
            Rvalue::Base64Transcode { op, .. } => {
                let value = args.first().ok_or_else(|| {
                    EmitError::new("a base64 transcoder takes one string argument")
                })?;
                let adapter = match op {
                    Base64Op::Encode => crate::thrown::BTOA_FN,
                    Base64Op::Decode => crate::thrown::ATOB_FN,
                };
                let value_text = self.string_like_operand_expr(value, "base64 input")?;
                (
                    RenderedCall::propagating(
                        RustExpr::atom(adapter)
                            .postfix(format!("({})", value_text.looked_at().delimited())),
                    ),
                    self.type_id(Type::String)?,
                )
            }
            Rvalue::DataViewAccess { write, element, .. } => {
                let source_ty = if *write {
                    self.none_ty
                } else if element.is_bigint() {
                    self.type_id(Type::BigInt)?
                } else {
                    self.type_id(Type::Float)?
                };
                (self.data_view_access(*write, *element, &args)?, source_ty)
            }
            Rvalue::BigIntCall { op, .. } => (
                self.bigint_builtin_call(*op, &args)?,
                self.type_id(if op.returns_string() {
                    Type::String
                } else {
                    Type::BigInt
                })?,
            ),
            Rvalue::PyStrCall { op: str_op, .. } => self.py_str_fallible_call(*str_op, &args)?,
            Rvalue::PyNumericCall { op: numeric_op, .. } => (
                self.py_int_call(*numeric_op, &args)?,
                self.type_id(crate::py_int::py_numeric_op_result(
                    *numeric_op,
                    self.type_id(Type::PyInt)?,
                ))?,
            ),
            Rvalue::HostModuleCall { op, .. } => (
                self.host_module_call(*op, &args)?,
                self.host_module_call_source_ty(*op)?,
            ),
            Rvalue::UrlNew { .. } => (self.url_new_call(&args)?, self.url_call_source_ty(true)?),
            Rvalue::UrlOp { .. } => (
                self.url_set_href_call(&args)?,
                self.url_call_source_ty(false)?,
            ),
            Rvalue::RegExpCompile { .. } => {
                let pattern = args.first().map_or_else(
                    || Ok(RustExpr::atom("String::new()")),
                    |arg| self.string_like_operand_expr(arg, "RegExp pattern"),
                )?;
                let flags = args.get(1).map_or_else(
                    || Ok(RustExpr::atom("String::new()")),
                    |arg| self.string_like_operand_expr(arg, "RegExp flags"),
                )?;
                let source_ty = self.regexp_class_ty().ok_or_else(|| {
                    EmitError::new("a RegExp compile call needs the RegExp class type interned")
                })?;
                (
                    RenderedCall::propagating(RustExpr::atom(format!(
                        "{}({pattern}, {flags})",
                        crate::thrown::REGEXP_COMPILE_FN,
                        pattern = pattern.delimited(),
                        flags = flags.delimited()
                    ))),
                    source_ty,
                )
            }
            Rvalue::UriTranscode { op, .. } => {
                let value = args
                    .first()
                    .ok_or_else(|| EmitError::new("a URI transcoder takes one string argument"))?;
                let adapter = match op {
                    UriTranscodeOp::Decode => crate::thrown::DECODE_URI_FN,
                    UriTranscodeOp::DecodeComponent => crate::thrown::DECODE_URI_COMPONENT_FN,
                    UriTranscodeOp::Encode => crate::thrown::ENCODE_URI_FN,
                    UriTranscodeOp::EncodeComponent => crate::thrown::ENCODE_URI_COMPONENT_FN,
                };
                let value_text = self.string_like_operand_expr(value, "URI transcoder input")?;
                (
                    RenderedCall::propagating(
                        RustExpr::atom(adapter)
                            .postfix(format!("({})", value_text.looked_at().delimited())),
                    ),
                    self.type_id(Type::String)?,
                )
            }
            Rvalue::FastCheckRun {
                arbitraries,
                predicate,
                parameters,
            } => (
                RenderedCall::propagating(self.fast_check_run_expr(
                    arbitraries,
                    predicate,
                    parameters.as_ref(),
                )?),
                self.type_id(Type::UNDEFINED)?,
            ),
            other => {
                return Err(EmitError::new(format!(
                    "internal: `{other:?}` is not a fallible operation"
                )));
            }
        };
        // A throwing op that answers text (`JSON.stringify`, `atob`, a
        // decode, a digest) builds it as a UTF-8 `String`; a JavaScript string
        // result is that text as a `JsString`. `From`'s identity impl keeps an
        // op that already answers `JsString` unchanged.
        let answered = if self.mir.types.get(source_ty) == Some(&Type::String)
            && !matches!(op, Rvalue::JsonParse { .. })
        {
            if text.propagates() {
                text.map_call(|call| format!("{call}.map(JsString::from)", call = call.tight()))
            } else {
                text.map_call(|call| format!("JsString::from({call})", call = call.delimited()))
            }
        } else {
            text
        };
        Ok(FallibleOpCall {
            text: self.answer_strayed_call(op, answered, source_ty)?,
            source_ty,
        })
    }

    /// Renders `JSON.parse`. A source-declared, decodable target is a typed
    /// entry boundary: parse AND decode strictly, throwing a catchable
    /// `TypeError` on a mismatch (see `emitter::json_decode`). Otherwise the
    /// parse answers a dynamic value, and the destination's own type drives the
    /// ordinary coercion from the erased carrier.
    fn json_parse_call(
        &self,
        target: Option<TypeId>,
        args: &[Operand],
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        let text = args
            .first()
            .ok_or_else(|| EmitError::new("JSON parse takes one string argument"))?;
        if !matches!(
            self.mir.types.get(self.operand_ty(text)?),
            Some(Type::String | Type::PyStr)
        ) {
            return Err(EmitError::new("JSON parse input must be a string"));
        }
        if let Some(decoded) = self.json_decode_target(target) {
            let call = format!(
                "{}({})",
                super::json_decode::json_decode_entry_name(decoded),
                self.operand_expr(text)?.looked_at().delimited()
            );
            return Ok((RenderedCall::propagating(RustExpr::atom(call)), decoded));
        }
        let call = format!(
            "{}({})",
            crate::thrown::JSON_PARSE_FN,
            self.operand_expr(text)?.looked_at().delimited()
        );
        Ok((
            RenderedCall::propagating(RustExpr::atom(call)),
            self.type_id(Type::Unknown)?,
        ))
    }
}

impl FunctionEmitter<'_> {
    /// Build a clap command from the declarations and extract each destination
    /// once. Usage errors and help unwind through Python's SystemExit.
    fn py_parse_args_expr(
        &self,
        parser: &smelt_hir::PyParser,
        argv: Option<&Operand>,
        values: &[Operand],
        error: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        use smelt_hir::PyArgumentKind as Kind;
        use std::fmt::Write as _;
        let value = |index: usize| {
            let operand = values
                .get(index)
                .ok_or_else(|| EmitError::new("missing parser configuration"))?;
            self.operand_expr(operand)
                .map(|expr| expr.tight().into_owned())
        };
        let mut command =
            String::from("::clap::Command::new(\"program\").disable_version_flag(true)");
        if let Some(description) = &parser.description {
            let _ = write!(command, ".about({})", value(*description)?);
        }
        let mut fields = String::new();
        for arg in &parser.arguments {
            let id = format!("{:?}", arg.destination);
            let _ = write!(command, ".arg(::clap::Arg::new({id})");
            if let Some(option) = arg.spelling.strip_prefix("--") {
                let long = format!("{option:?}");
                let _ = write!(command, ".long({long})");
            }
            if let Some(help) = &arg.help {
                let _ = write!(command, ".help({})", value(*help)?);
            }
            if let Some(name) = &arg.metavar {
                let metavar = format!("{name:?}");
                let _ = write!(command, ".value_name({metavar})");
            }
            match arg.kind {
                Kind::Flag => {
                    command.push_str(".action(::clap::ArgAction::SetTrue)");
                    let _ = write!(fields, "smelt_matches.get_flag({id})");
                }
                Kind::Many => {
                    command.push_str(".num_args(0..)");
                    let _ = write!(
                        fields,
                        "SmeltList::from(smelt_matches.remove_many::<String>({id}).into_iter().flatten().collect::<Vec<_>>())"
                    );
                }
                Kind::Text | Kind::Path => {
                    let _ = write!(fields, "smelt_matches.remove_one::<String>({id})");
                    if arg.kind == Kind::Path {
                        fields.push_str(".map(|smelt_path| smelt_py_path::path(&smelt_path))");
                    }
                    if arg.required {
                        fields.push_str(".expect(\"clap validated required argument\")");
                    } else if let Some(index) = arg.default {
                        let _ = write!(fields, ".unwrap_or({})", value(index)?);
                    }
                }
            }
            let _ = write!(command, ".required({}))", arg.required);
            fields.push(',');
        }
        let words = if let Some(given) = argv {
            let words_expr = self.operand_borrow_expr(given)?;
            format!(
                "smelt_py_argv().to_vec().into_iter().take(1).chain({}.to_vec())",
                words_expr.tight()
            )
        } else {
            "smelt_py_argv().to_vec()".to_owned()
        };
        let result = if let Some(message) = error {
            let diagnostic = self.operand_expr(message)?;
            format!(
                "Err::<(), _>({command}.error(::clap::error::ErrorKind::ValueValidation, {}))",
                diagnostic.tight()
            )
        } else {
            format!("{command}.try_get_matches_from({words}).map(|mut smelt_matches| ({fields}))")
        };
        Ok(RustExpr::atom(format!(
            "{result}.map_err(|smelt_error| {{ let smelt_status = smelt_error.exit_code() as u8; let _ = smelt_error.print(); SmeltPyException::new(&[\"SystemExit\", \"BaseException\"], vec![SmeltPyException::arg(&i64::from(smelt_status))]).with_status(smelt_status).into_error() }})"
        )))
    }
}
