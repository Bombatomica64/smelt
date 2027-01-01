//! List query and fold emission helpers.

use super::*;
use crate::emitter::list_chain::ListChain;
use crate::rust::RustExpr;
use smelt_hir::{FunctionType, ListWalk};
use smelt_mir::list_borrow::ElementBorrow;

/// An array method's call of a callback over a list, as the source writes it.
#[derive(Clone, Copy)]
struct CallbackWalk<'mir> {
    /// The list walked.
    list: &'mir Operand,
    /// The list's type.
    list_ty: TypeId,
    /// The type of its elements.
    element_ty: TypeId,
    /// The callback.
    callback: &'mir Operand,
    /// Which elements are visited when the callback changes the list.
    walk: ListWalk,
    /// Whether the method calls the callback for no hole.
    skips_holes: bool,
}

/// Shared Rust fragments for closure-backed list callback iteration.
struct ListCallbackIterationParts {
    /// Statements that bind the callbacks of the methods in front of this one, where
    /// the list walked is not made (`emitter::list_chain`).
    steps: String,
    /// Statements that must run before iterating the callback receiver.
    prefix: String,
    /// Rust expression used as the iterable callback receiver.
    iter_text: String,
    /// Rendered callback arguments in JavaScript callback ABI order.
    call_args: Vec<String>,
    /// Whether `iter_text` borrows a snapshot `prefix` binds in the block.
    borrows_snapshot: bool,
    /// How long the walk may keep the list borrowed.
    borrow: ElementBorrow,
    /// Which elements the walk reaches when the callback changes the list.
    walk: ListWalk,
    /// Whether the walk gives the items themselves, and not references to them.
    is_given: bool,
    /// Whether an item may be the hole of a `number[]`.
    has_holes: bool,
}

impl ListCallbackIterationParts {
    /// The iterator over the `(index, item)` pairs the callback is called with.
    ///
    /// Held, the pairs are `(usize, &T)` under one borrow of the list.
    /// Released, each `(usize, T)` is read when its turn comes and no borrow is
    /// held while the callback runs (`SmeltList::visit_entries`).
    fn entries(&self) -> String {
        if !self.steps.is_empty() {
            return format!("{}.enumerate()", self.iter_text);
        }
        match (self.borrow, self.walk) {
            (ElementBorrow::Hold, _) => format!("{}.iter().enumerate()", self.iter_text),
            (ElementBorrow::Release, ListWalk::Method) => {
                format!("{}.visit_entries()", self.iter_text)
            }
            (ElementBorrow::Release, ListWalk::Iterator) => {
                format!("{}.iterate_entries()", self.iter_text)
            }
        }
    }

    /// `text`, an expression over the reference `smelt_item`, in a closure over
    /// [`Self::entries`].
    fn over_item(&self, text: &str) -> String {
        if self.is_given {
            format!("{{ let smelt_item = &smelt_item; {text} }}")
        } else {
            text.to_owned()
        }
    }

    /// The iterator adapter that drops the holes of a `number[]` from an array
    /// callback's iteration, or nothing.
    ///
    /// JavaScript's `forEach`, `map`, `filter`, `some` and `every` never call
    /// their callback for a hole (`find`/`findIndex` do, with `undefined`). Placed
    /// after `enumerate()`, so the callback still sees each element's own index.
    const fn hole_skip(&self) -> &'static str {
        match (self.has_holes, self.is_given) {
            (false, _) => "",
            (true, true) => ".filter(|smelt_entry| !smelt_is_number_hole(smelt_entry.1))",
            (true, false) => ".filter(|smelt_entry| !smelt_is_number_hole(*smelt_entry.1))",
        }
    }
}

/// What a `find` method answers about the entry it found.
#[derive(Clone, Copy)]
enum FoundEntry {
    /// `find`, `findLast`: the element.
    Item,
    /// `findIndex`, `findLastIndex`: its index.
    Index,
}

/// The variable that holds the callback of a list operation.
const CALLBACK: &str = "smelt_callback";

/// What `reduce` throws that has nothing to start from.
const EMPTY_REDUCE: &str = "Reduce of empty array with no initial value";

/// A block of `prefix` then `tail`.
///
/// Before edition 2024 a tail expression's temporaries outlive the block's locals,
/// so a borrow of a snapshot bound in `prefix` needs the value bound first.
fn iteration_block(prefix: &str, tail: &str, borrows_snapshot: bool) -> String {
    if borrows_snapshot {
        format!("{{ {prefix}let smelt_value = {tail}; smelt_value }}")
    } else {
        format!("{{ {prefix}{tail} }}")
    }
}

/// The receiver a walk over the handle bound to `smelt_array` reads: the
/// buffer under one borrow, or the handle itself.
fn walked_array(borrow: ElementBorrow) -> String {
    let array = RustExpr::path("smelt_array");
    match borrow {
        ElementBorrow::Hold => list_read_expr(&array).into_string(),
        ElementBorrow::Release => array.into_string(),
    }
}

/// The searched value of a scan that compares every element with it: the
/// statement that builds it once before the scan, and the reference the
/// comparison reads. A binding is read in place and needs no statement.
pub(super) fn search_needle(value: &RustExpr) -> (String, String) {
    let borrowed = value.borrowed_value().into_string();
    if value.is_trivial_place() || value.has_clone_tail() {
        (String::new(), borrowed)
    } else {
        (
            format!("let smelt_needle = {borrowed}; "),
            "smelt_needle".to_owned(),
        )
    }
}

/// `value` after the statements in `binding`, if there are any.
pub(super) fn in_block(binding: &str, value: RustExpr) -> RustExpr {
    if binding.is_empty() {
        value
    } else {
        RustExpr::atom(format!("{{ {binding}{} }}", value.as_block_value()))
    }
}

impl FunctionEmitter<'_> {
    /// Converts a list search operation to Rust text.
    ///
    /// Handles `Array.prototype.indexOf`/`lastIndexOf`, including the optional
    /// JavaScript `fromIndex` argument. The emitted code searches every element
    /// but keeps the absolute element index so that a restricting window applied
    /// through `from_index` still reports the original position. JavaScript
    /// truncates `fromIndex` toward zero (`as i64`), lets negative values count
    /// back from the end, and treats it as the *first* searched index for
    /// `indexOf` and the *highest* searched index for `lastIndexOf`.
    pub(super) fn list_search_expr(
        &self,
        op: smelt_hir::ListSearchOp,
        list: &Operand,
        item: &Operand,
        from_index: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list search receiver must be a list"));
        };
        let element_ty = *item_ty;
        let by_identity = self.token_member_search(element_ty, item)?;
        let item_text = if let Some((needle, _)) = &by_identity {
            RustExpr::loose(needle.clone())
        } else if self.operand_ty(item)? == element_ty {
            self.operand_expr(item)?
        } else {
            self.rendered_at_type(
                &self.operand_expr(item)?,
                self.operand_ty(item)?,
                element_ty,
                &self.render_scope(),
            )?
        };
        // `operand_borrow_expr` is this borrow, plus the shared-capture guard the
        // hand-rolled version lacked (see its doc comment); the list's own shared
        // buffer is then read through `list_read_expr`.
        let borrowed_list_text = list_read_expr(&self.operand_borrow_expr(list)?);
        let method_name = match op {
            smelt_hir::ListSearchOp::Find => "position",
            smelt_hir::ListSearchOp::RFind => "rposition",
        };
        // Without a `fromIndex` this reduces to a direct `position`/`rposition`
        // scan over the borrowed list. JavaScript `indexOf` compares with strict
        // equality: `NaN` never matches and `+0`/`-0` are equal, which is `f64`'s
        // own `==`. Other value-typed elements compare by JS value and
        // reference-typed elements structurally.
        let Some(from_index_operand) = from_index else {
            if let Some((needle, matches)) =
                self.member_search(&RustExpr::path("smelt_item"), element_ty, item)?
            {
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_needle = {needle}; {borrowed_list_text}.iter().{method_name}(|smelt_item| {matches}).map_or(-1.0, |smelt_idx| smelt_idx as f64) }}",
                    borrowed_list_text = borrowed_list_text.tight()
                )));
            }
            if by_identity.is_none() && self.list_item_uses_same_value_zero(element_ty) {
                if self.mir.types.get(element_ty) == Some(&Type::Float) {
                    return Ok(RustExpr::atom(format!(
                        "{{ let smelt_needle = {item_text}; {borrowed_list_text}.iter().{method_name}(|smelt_item| *smelt_item == smelt_needle).map_or(-1.0, |smelt_idx| smelt_idx as f64) }}",
                        item_text = item_text.delimited(),
                        borrowed_list_text = borrowed_list_text.tight()
                    )));
                }
                let test = self.item_is_needle(element_ty, true)?;
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_needle = {item_text}; {borrowed_list_text}.iter().{method_name}(|smelt_item| {test}).map_or(-1.0, |smelt_idx| smelt_idx as f64) }}",
                    item_text = item_text.delimited(),
                    borrowed_list_text = borrowed_list_text.tight()
                )));
            }
            // A needle built around a local (`Some(row)`) is built once: the
            // closure runs for every element.
            let same_type_test = || self.member_test(element_ty, false);
            let found = match by_identity.map_or_else(same_type_test, |(_, test)| Ok(Some(test)))? {
                None if matches!(self.mir.types.get(element_ty), Some(Type::Optional(..))) => {
                    Some("*smelt_item == smelt_needle".to_owned())
                }
                member => member,
            };
            if let Some(test) = found {
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_needle = {item_text}; {borrowed_list_text}.iter().{method_name}(|smelt_item| {test}).map_or(-1.0, |smelt_idx| smelt_idx as f64) }}",
                    item_text = item_text.delimited(),
                    borrowed_list_text = borrowed_list_text.tight()
                )));
            }
            let (binding, needle) = search_needle(&item_text);
            return Ok(in_block(&binding, borrowed_list_text.postfix(format!(
                ".iter().{method_name}(|smelt_item| smelt_item == {needle}).map_or(-1.0, |smelt_idx| smelt_idx as f64)"
            ))));
        };
        // The `fromIndex` form keeps absolute element indexes while restricting
        // the searched window, so it enumerates and applies the same match
        // predicate bound to a single `item: &T` reference. The enumerate
        // iterator yields `(usize, &T)`, so `find` binds `item: &&T` and the
        // predicate is applied to `*item` (`&T`).
        // Bind the predicate parameter to the concrete element type. When the
        // closure is hoisted into its own `let smelt_predicate = ...` binding it
        // is no longer inline in the iterator chain, so Rust cannot infer the
        // element type from `&_`; spelling it out keeps the standalone binding
        // well-typed (E0282).
        let element_type_text = self.signature_type(element_ty)?;
        let predicate = if let Some((_, test)) = by_identity {
            format!("|smelt_item: &{element_type_text}| {test}")
        } else if self.list_item_uses_same_value_zero(element_ty) {
            if self.mir.types.get(element_ty) == Some(&Type::Float) {
                "|item: &f64| *item == smelt_needle".to_owned()
            } else {
                format!(
                    "|smelt_item: &{element_type_text}| {}",
                    self.item_is_needle(element_ty, true)?
                )
            }
        } else if let Some(test) = self.member_test(element_ty, false)? {
            format!("|smelt_item: &{element_type_text}| {test}")
        } else {
            format!("|smelt_item: &{element_type_text}| *smelt_item == smelt_needle")
        };
        let index_text = self.value_at_type(from_index_operand, self.type_id(Type::Float)?)?;
        // Normalize `fromIndex`: truncate toward zero, then translate a negative
        // value into an offset from the end. `indexOf` clamps the start into
        // `[0, len]`; `lastIndexOf` clamps the inclusive end into `[-1, len - 1]`,
        // where a fully-out-of-range negative end means "search nothing". The
        // enumerate iterator yields `(usize, &T)`, so `find` binds `item: &&T`
        // and the predicate is applied to `*item` (`&T`).
        match op {
            smelt_hir::ListSearchOp::Find => Ok(RustExpr::atom(format!(
                "{{ let smelt_needle = {item_text}; let smelt_predicate = {predicate}; let smelt_list = &{borrowed_list_text}; let smelt_len = smelt_list.len() as i64; let smelt_raw = {index_text} as i64; let smelt_start = if smelt_raw < 0 {{ (smelt_len + smelt_raw).max(0) }} else {{ smelt_raw }} as usize; smelt_list.iter().enumerate().skip(smelt_start).find(|(_, smelt_item)| smelt_predicate(*smelt_item)).map_or(-1.0, |(smelt_idx, _)| smelt_idx as f64) }}",
                item_text = item_text.delimited(),
                borrowed_list_text = borrowed_list_text.tight(),
                index_text = index_text.as_cast_operand()
            ))),
            smelt_hir::ListSearchOp::RFind => Ok(RustExpr::atom(format!(
                "{{ let smelt_needle = {item_text}; let smelt_predicate = {predicate}; let smelt_list = &{borrowed_list_text}; let smelt_len = smelt_list.len() as i64; let smelt_raw = {index_text} as i64; let smelt_end = if smelt_raw < 0 {{ smelt_len + smelt_raw }} else {{ smelt_raw.min(smelt_len - 1) }}; if smelt_end < 0 {{ -1.0 }} else {{ let smelt_take = (smelt_end as usize).saturating_add(1).min(smelt_list.len()); smelt_list.iter().enumerate().take(smelt_take).rev().find(|(_, smelt_item)| smelt_predicate(*smelt_item)).map_or(-1.0, |(smelt_idx, _)| smelt_idx as f64) }} }}",
                item_text = item_text.delimited(),
                borrowed_list_text = borrowed_list_text.tight(),
                index_text = index_text.as_cast_operand()
            ))),
        }
    }

    /// Converts a closure-backed callback list operation to Rust iterator text.
    pub(super) fn list_callback_expr(
        &self,
        op: smelt_hir::ListCallbackOp,
        walk: ListWalk,
        list: &Operand,
        callback: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(collected) = self.collected_chain(op, list, callback, dest_ty)? {
            return Ok(collected);
        }
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(list_element_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list callback receiver must be a list"));
        };
        let source = CallbackWalk {
            list,
            list_ty,
            element_ty: *list_element_ty,
            callback,
            walk,
            skips_holes: !matches!(
                op,
                smelt_hir::ListCallbackOp::Find
                    | smelt_hir::ListCallbackOp::FindIndex
                    | smelt_hir::ListCallbackOp::FindLast
                    | smelt_hir::ListCallbackOp::FindLastIndex
            ),
        };
        self.list_callback_closure(op, source, dest_ty)
    }

    /// Emits a list callback operation through a normal MIR closure body.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "three callback ops have a dedicated closure; every other op takes the shared predicate path below"
    )]
    fn list_callback_closure(
        &self,
        op: smelt_hir::ListCallbackOp,
        source: CallbackWalk<'_>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match op {
            smelt_hir::ListCallbackOp::Map => {
                return self.list_map_closure(source, dest_ty);
            }
            smelt_hir::ListCallbackOp::ForEach => {
                return self.list_for_each_closure(source, dest_ty);
            }
            smelt_hir::ListCallbackOp::FlatMap => {
                return self.list_flat_map_closure(source, dest_ty);
            }
            _ => {}
        }
        let CallbackWalk {
            list_ty,
            element_ty,
            callback,
            ..
        } = source;
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("list callback receiver must be a list"));
        };
        let closure_expr = self.called_callback_expr(callback)?;
        let list_iteration = self.list_callback_iteration_parts(source, function_ty)?;
        let call_args = &list_iteration.call_args;
        let answer = self.callback_answer(CALLBACK, function_ty, &call_args.join(", "));
        let call_text = self.callback_truth(&answer, function_ty)?;
        let prefix = format!(
            "{steps}let {CALLBACK} = {closure_expr}; {prefix}",
            steps = list_iteration.steps,
            prefix = list_iteration.prefix,
            closure_expr = closure_expr.delimited()
        );
        let entries = list_iteration.entries();
        let borrows_snapshot = list_iteration.borrows_snapshot;
        let skip = list_iteration.hole_skip();
        match op {
            smelt_hir::ListCallbackOp::Filter => {
                if dest_ty != list_ty {
                    return Err(EmitError::new(
                        "array filter destination must match the receiver list type",
                    ));
                }
                Ok(RustExpr::from(iteration_block(
                    &prefix,
                    &format!(
                        "{entries}{skip}.filter_map(|(smelt_index, smelt_item)| {kept}).collect::<Vec<_>>()",
                        kept = list_iteration.over_item(&format!(
                            "if {call_text} {{ Some(smelt_item.clone()) }} else {{ None }}",
                            call_text = call_text.delimited()
                        ))
                    ),
                    borrows_snapshot,
                )))
            }
            smelt_hir::ListCallbackOp::Find | smelt_hir::ListCallbackOp::FindLast => {
                // Over elements that may be `undefined` themselves the answer
                // has the element's own type, and "found one that is
                // `undefined`" reads like "found none".
                let nested = dest_ty == element_ty && self.is_undefined_optional(element_ty);
                if !nested
                    && self.mir.types.get(dest_ty)
                        != Some(&Type::Optional(element_ty, smelt_hir::Absence::Undefined))
                {
                    return Err(EmitError::new(
                        "array find destination must be optional element type",
                    ));
                }
                let direction = if matches!(op, smelt_hir::ListCallbackOp::FindLast) {
                    ".rev()"
                } else {
                    ""
                };
                Ok(RustExpr::from(iteration_block(
                    &prefix,
                    &format!(
                        "{found}{flatten}",
                        found = self.list_find_map(
                            &list_iteration,
                            element_ty,
                            direction,
                            &call_text,
                            FoundEntry::Item,
                        )?,
                        flatten = if nested { ".flatten()" } else { "" }
                    ),
                    borrows_snapshot,
                )))
            }
            smelt_hir::ListCallbackOp::FindIndex | smelt_hir::ListCallbackOp::FindLastIndex => {
                if self.mir.types.get(dest_ty) != Some(&Type::Float) {
                    return Err(EmitError::new(
                        "array findIndex destination must be a number",
                    ));
                }
                let direction = if matches!(op, smelt_hir::ListCallbackOp::FindLastIndex) {
                    ".rev()"
                } else {
                    ""
                };
                Ok(RustExpr::from(iteration_block(
                    &prefix,
                    &format!(
                        "{found}.unwrap_or(-1.0)",
                        found = self.list_find_map(
                            &list_iteration,
                            element_ty,
                            direction,
                            &call_text,
                            FoundEntry::Index,
                        )?
                    ),
                    borrows_snapshot,
                )))
            }
            smelt_hir::ListCallbackOp::Some | smelt_hir::ListCallbackOp::Every => {
                if self.mir.types.get(dest_ty) != Some(&Type::Bool) {
                    return Err(EmitError::new(
                        "array predicate destination must be boolean",
                    ));
                }
                let method = if matches!(op, smelt_hir::ListCallbackOp::Some) {
                    "any"
                } else {
                    "all"
                };
                Ok(RustExpr::from(iteration_block(
                    &prefix,
                    &format!(
                        "{entries}{skip}.{method}(|(smelt_index, smelt_item)| {answer})",
                        answer = list_iteration.over_item(call_text.delimited())
                    ),
                    borrows_snapshot,
                )))
            }
            smelt_hir::ListCallbackOp::Map
            | smelt_hir::ListCallbackOp::ForEach
            | smelt_hir::ListCallbackOp::FlatMap => Err(EmitError::new(
                "list callback operation should have been handled before predicate emission",
            )),
        }
    }

    /// Emits `Array.map` for full MIR closures that cannot use callback trees.
    fn list_map_closure(
        &self,
        source: CallbackWalk<'_>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let CallbackWalk { callback, .. } = source;
        let Some(Type::List(dest_item_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("array map destination must be a list"));
        };
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("list callback must be a function"));
        };
        let closure_expr = self.called_callback_expr(callback)?;
        let list_iteration = self.list_callback_iteration_parts(source, function_ty)?;
        let call_args = &list_iteration.call_args;
        let answer = self.callback_answer(CALLBACK, function_ty, &call_args.join(", "));
        let value_text = self.mapped_value(&answer, function_ty, *dest_item_ty)?;
        // `map` does not call the callback on a hole and leaves a hole at the
        // same index of its result. Only a `number[]` result holds a hole
        // (`element_missing_value`); mapping to any other element type calls the
        // callback with the hole, which reads as `undefined` text and as NaN in
        // arithmetic (a known limit: such a result has no hole to keep).
        let keeps_holes = self.mir.types.get(*dest_item_ty) == Some(&Type::Float);
        let mapped_text = if !list_iteration.has_holes || !keeps_holes {
            value_text
        } else {
            RustExpr::atom(format!(
                "if smelt_is_number_hole(*smelt_item) {{ {hole} }} else {{ {value} }}",
                hole = self.element_missing_value(*dest_item_ty)?.delimited(),
                value = value_text.delimited()
            ))
        };
        Ok(RustExpr::from(iteration_block(
            &format!(
                "let smelt_callback = {closure_expr}; {}",
                list_iteration.prefix,
                closure_expr = closure_expr.delimited()
            ),
            &match (list_iteration.borrow, source.walk) {
                // An element removed before its turn is not mapped, and the
                // result keeps its place: it has the length the list started
                // with.
                (ElementBorrow::Release, ListWalk::Method) => format!(
                    "{list}.visit_slots().map(|(smelt_index, smelt_slot)| match smelt_slot {{ Some(smelt_item) => {mapped}, None => {missing} }}).collect::<Vec<_>>()",
                    list = list_iteration.iter_text,
                    mapped = list_iteration.over_item(mapped_text.delimited()),
                    missing = self.removed_element_value(*dest_item_ty)?.delimited()
                ),
                (ElementBorrow::Hold, _) | (ElementBorrow::Release, ListWalk::Iterator) => format!(
                    "{}.map(|(smelt_index, smelt_item)| {{ {} }}).collect::<Vec<_>>()",
                    list_iteration.entries(),
                    list_iteration.over_item(mapped_text.delimited())
                ),
            },
            list_iteration.borrows_snapshot,
        )))
    }

    /// Emits `Array.forEach` for function callbacks without inline callback trees.
    fn list_for_each_closure(
        &self,
        source: CallbackWalk<'_>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let CallbackWalk { callback, .. } = source;
        if dest_ty != self.none_ty {
            return Err(EmitError::new("array forEach destination must be none"));
        }
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("list callback must be a function"));
        };
        let closure_expr = self.called_callback_expr(callback)?;
        let list_iteration = self.list_callback_iteration_parts(source, function_ty)?;
        let call_args = &list_iteration.call_args;
        let call_text = self.callback_answer(CALLBACK, function_ty, &call_args.join(", "));
        Ok(RustExpr::atom(format!(
            "{{ {}let {CALLBACK} = {closure_expr}; {}{}{}.for_each(|(smelt_index, smelt_item)| {{ {} }}); () }}",
            list_iteration.steps,
            list_iteration.prefix,
            list_iteration.entries(),
            list_iteration.hole_skip(),
            list_iteration.over_item(&format!("let _ = {};", call_text.delimited())),
            closure_expr = closure_expr.delimited()
        )))
    }

    /// Emits `Array.flatMap` for function callbacks without inline callback trees.
    fn list_flat_map_closure(
        &self,
        source: CallbackWalk<'_>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let CallbackWalk { callback, .. } = source;
        let Some(Type::List(dest_item_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new("array flatMap destination must be a list"));
        };
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("list callback must be a function"));
        };
        let closure_expr = self.called_callback_expr(callback)?;
        let list_iteration = self.list_callback_iteration_parts(source, function_ty)?;
        let call_args = &list_iteration.call_args;
        let call = self.callback_invocation_expr(function_ty, &call_args.join(", "));
        let answer = self.flattened_answer(call, function_ty, *dest_item_ty)?;
        Ok(RustExpr::from(iteration_block(
            &format!(
                "let smelt_callback = {closure_expr}; {}",
                list_iteration.prefix,
                closure_expr = closure_expr.delimited()
            ),
            &format!(
                "{}.flat_map(|(smelt_index, smelt_item)| {{ {} }}).collect::<Vec<_>>()",
                list_iteration.entries(),
                list_iteration.over_item(&answer)
            ),
            list_iteration.borrows_snapshot,
        )))
    }

    /// What the callback `name` answers for `arguments`. What it throws leaves the walk:
    /// dropping the `Result` would carry on as if nothing had been thrown.
    pub(super) fn callback_answer(
        &self,
        name: &str,
        function_ty: &FunctionType,
        arguments: &str,
    ) -> RustExpr {
        let call = self.callback_call(name, function_ty, arguments);
        if !self.function_value_call_is_fallible(function_ty) {
            return call;
        }
        RustExpr::atom(format!(
            "({call}).unwrap_or_else(|smelt_error: {ERROR_BOX}| smelt_panic_throw(smelt_error))",
            call = call.delimited()
        ))
    }

    /// Whether `answer`, of a callback of the type `function_ty`, is true. `filter`,
    /// `find`, `some` and the like take an answer of any type, by the usual rules.
    pub(super) fn callback_truth(
        &self,
        answer: &RustExpr,
        function_ty: &FunctionType,
    ) -> Result<RustExpr, EmitError> {
        if self.mir.types.get(function_ty.return_ty) == Some(&Type::Bool) {
            return Ok(answer.clone());
        }
        self.value_truthy_expr(answer, function_ty.return_ty)
    }

    /// `answer`, of a callback of the type `function_ty`, as an item of the list `map`
    /// makes.
    pub(super) fn mapped_value(
        &self,
        answer: &RustExpr,
        function_ty: &FunctionType,
        item_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        self.rendered_at_type(answer, function_ty.return_ty, item_ty, &self.render_scope())
    }

    /// The items that `flatMap` makes of `call`, one call of a callback of the type
    /// `function_ty`: statements and a `Vec`.
    pub(super) fn flattened_answer(
        &self,
        call: RustExpr,
        function_ty: &FunctionType,
        dest_item_ty: TypeId,
    ) -> Result<String, EmitError> {
        let mut call_text = call;
        // A callback returning a generated union (`T | readonly T[]` as
        // `SmeltUnionN<..>`) is flattened through its erased form, as an
        // erased union always was.
        if self.concrete_union_members(function_ty.return_ty).is_some() {
            call_text = RustExpr::atom(format!(
                "IntoSmeltUnknown::into_smelt_unknown({})",
                call_text.delimited()
            ));
        }
        let flattened_text = match self.mir.types.get(function_ty.return_ty) {
            Some(Type::List(callback_item_ty)) => {
                let value_text = self.rendered_at_type(
                    &RustExpr::bound("smelt_value"),
                    *callback_item_ty,
                    dest_item_ty,
                    &self.render_scope(),
                )?;
                format!(
                    "smelt_result.into_iter().map(|smelt_value| {value_text}).collect::<Vec<_>>()",
                    value_text = value_text.delimited()
                )
            }
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_)) => {
                let unknown_ty = self.type_id(Type::Unknown)?;
                let value_text = self.rendered_at_type(
                    &RustExpr::bound("smelt_value"),
                    unknown_ty,
                    dest_item_ty,
                    &self.render_scope(),
                )?;
                self.carrier_format(self.carrier()?, format_args!(
                    "match smelt_result {{ SmeltUnknown::Array(smelt_values) => smelt_values.into_iter().map(|smelt_value| {value_text}).collect::<Vec<_>>(), smelt_value => vec![{value_text}] }}", value_text = value_text.delimited()
                ))
            }
            _ => {
                let value_text = self.rendered_at_type(
                    &RustExpr::path("smelt_result"),
                    function_ty.return_ty,
                    dest_item_ty,
                    &self.render_scope(),
                )?;
                format!("vec![{value_text}]", value_text = value_text.delimited())
            }
        };
        Ok(format!(
            "let smelt_result = {}; {flattened_text}",
            call_text.delimited()
        ))
    }

    /// Whether a list of `element_ty` may hold holes: only a TypeScript `number[]`
    /// stores them (`smelt_number_hole`).
    pub(super) fn may_hold_holes(&self, element_ty: TypeId) -> bool {
        self.indexes_utf16() && self.mir.types.get(element_ty) == Some(&Type::Float)
    }

    /// Whether `ty` is `T | undefined` with `undefined` as its absent value.
    pub(super) fn is_undefined_optional(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Optional(_, smelt_hir::Absence::Undefined))
        )
    }

    /// The element of type `item_ty` a walk that holds no borrow reads where the
    /// callback removed one ([`Self::element_missing_value`]). The value beside
    /// it fixes the type, so the absent one does not spell it again.
    pub(super) fn removed_element_value(&self, item_ty: TypeId) -> Result<RustExpr, EmitError> {
        if matches!(self.mir.types.get(item_ty), Some(Type::Optional(..))) {
            return Ok(RustExpr::path("None"));
        }
        let has_default = matches!(
            self.mir.types.get(item_ty),
            Some(Type::String | Type::List(_) | Type::Float | Type::Bool)
        );
        if self.indexes_utf16() && (has_default || self.missing_element_is_carried(item_ty)?) {
            return Ok(RustExpr::chain("smelt_missing()"));
        }
        self.element_missing_value(item_ty)
    }

    /// The `Option` of the first entry `call_text` accepts, for the `find`
    /// family.
    ///
    /// These methods visit every index below the starting length, so an
    /// element removed before its turn is handed to the callback as
    /// `undefined`, and finding it answers `undefined`.
    fn list_find_map(
        &self,
        iteration: &ListCallbackIterationParts,
        element_ty: TypeId,
        direction: &str,
        call_text: &RustExpr,
        found: FoundEntry,
    ) -> Result<String, EmitError> {
        let call = call_text.delimited();
        Ok(match (iteration.borrow, found) {
            (ElementBorrow::Hold, _) => format!(
                "{entries}{direction}.find_map(|(smelt_index, smelt_item)| {found})",
                entries = iteration.entries(),
                found = iteration.over_item(&format!(
                    "if {call} {{ Some({answer}) }} else {{ None }}",
                    answer = match found {
                        FoundEntry::Item => "smelt_item.clone()",
                        FoundEntry::Index => "smelt_index as f64",
                    }
                ))
            ),
            (ElementBorrow::Release, _) => {
                let missing = self.removed_element_value(element_ty)?;
                let (item, answer, flatten) = match found {
                    FoundEntry::Item => ("smelt_slot.clone()", "smelt_slot", ".flatten()"),
                    FoundEntry::Index => ("smelt_slot", "smelt_index as f64", ""),
                };
                format!(
                    "{list}.visit_slots(){direction}.find_map(|(smelt_index, smelt_slot)| {{ let smelt_item = &{item}.unwrap_or_else(|| {missing}); if {call} {{ Some({answer}) }} else {{ None }} }}){flatten}",
                    list = iteration.iter_text,
                    missing = missing.delimited()
                )
            }
        })
    }

    /// Renders an invocation of the `smelt_callback` binding used by the array
    /// callback lowerings.
    ///
    /// A callback whose type is an erased JS rest callable is a
    /// `SmeltErasedFunction` value rather than a Rust `Fn`, so it must be invoked
    /// through the erased callable ABI (`.call(..)`). Every other callback is a
    /// concrete closure and uses direct call syntax.
    pub(super) fn callback_invocation_expr(
        &self,
        function_ty: &FunctionType,
        args: &str,
    ) -> RustExpr {
        self.callback_call(CALLBACK, function_ty, args)
    }

    /// [`Self::callback_invocation_expr`] of the callback bound to `name`.
    fn callback_call(&self, name: &str, function_ty: &FunctionType, args: &str) -> RustExpr {
        if self.is_erased_unknown_rest_function(function_ty) {
            // `SmeltErasedFunction::call` answers `SmeltUnknown` whatever the
            // callback's DECLARED return type is, while every caller here
            // treats the text as that declared type. Read it back out through
            // the checked extraction so a `(...args: any[]) => string` mapper
            // yields `String`s.
            let call = RustExpr::chain(format!("{name}.call({args})")).owned();
            if self.renders_erased(function_ty.return_ty).unwrap_or(false) {
                return call;
            }
            self.extract_rendered(&call, function_ty.return_ty, &self.render_scope())
                .unwrap_or(call)
        } else {
            RustExpr::atom(format!("({name})({args})")).owned()
        }
    }

    /// Build shared list-iteration text for closure-backed array callbacks.
    ///
    /// Most callbacks only consume `(item)` or `(item, index)`, so the emitter
    /// can borrow the original receiver and clone each item as it is passed.
    /// JavaScript's optional third callback argument observes the whole source
    /// array; only that ABI needs a stable cloned snapshot named
    /// `smelt_array`.
    ///
    /// Builds the shared iteration scaffolding (receiver prefix, iterator text,
    /// and per-element call arguments) for an array callback lowering.
    ///
    /// The callback's declared parameters decide how many of `(item, index,
    /// array)` are forwarded and how each is coerced; a third parameter forces a
    /// cloned `smelt_array` snapshot so the callback can observe the whole source.
    fn list_callback_iteration_parts(
        &self,
        source: CallbackWalk<'_>,
        function_ty: &FunctionType,
    ) -> Result<ListCallbackIterationParts, EmitError> {
        let CallbackWalk {
            list,
            list_ty,
            element_ty,
            callback,
            walk,
            skips_holes,
        } = source;
        if let Some(chain) = self.chain_for(list, skips_holes && function_ty.params.len() < 2)? {
            let call_args = self.item_arguments(function_ty, element_ty, (false, chain.is_lent))?;
            return Ok(ListCallbackIterationParts {
                steps: chain.steps,
                prefix: String::new(),
                iter_text: chain.items,
                call_args: vec![call_args],
                borrows_snapshot: chain.borrows_handle,
                borrow: ElementBorrow::Hold,
                walk,
                is_given: !chain.is_lent,
                has_holes: chain.has_holes,
            });
        }
        let borrow = self.walk_borrow(list, callback);
        let owned_list_text = self.operand_expr(list)?;
        // `operand_borrow_expr` is this borrow, plus the shared-capture guard the
        // hand-rolled version lacked (see its doc comment). That guard matters here:
        // this emitter invokes a callback, so a `Ref` guard spanning the call would
        // panic "already borrowed".
        //
        // The `Ref` this takes on the list's own cell spans the callback, so it
        // is only taken where the callback cannot write the list (`walk_borrow`).
        // Otherwise the walk goes through a handle on the list and holds no
        // borrow while the callback runs.
        let borrowed_list_text = self.operand_borrow_expr(list)?;
        // A variadic erased callback (`(...args: any[]) => any`, a
        // `SmeltErasedFunction`) has ONE Rust parameter, its rest list, and
        // JavaScript fills that list with every argument the array method
        // supplies: `(item, index, array)`. Binding the element to the rest
        // slot converted the element itself into the argument list (an object
        // element panicked "unknown is not iterable"). Pack the arguments
        // instead, erased at the boundary the callee already declares.
        if self.is_erased_unknown_rest_function(function_ty) {
            let item =
                self.erase_rendered(&RustExpr::path("smelt_item").cloned_value(), element_ty)?;
            let array =
                self.erase_rendered(&RustExpr::path("smelt_array").cloned_value(), list_ty)?;
            return Ok(ListCallbackIterationParts {
                steps: String::new(),
                is_given: borrow == ElementBorrow::Release,
            has_holes: self.may_hold_holes(element_ty),
                prefix: format!("let smelt_array = {owned_list_text}; ", owned_list_text = owned_list_text.named_for_a_look().delimited()),
                iter_text: walked_array(borrow),
                call_args: vec![self.carrier_format(self.carrier()?, format_args!(
                    "SmeltList::from(vec![{item}, SmeltUnknown::Number(smelt_index as f64), {array}])", item = item.delimited(), array = array.delimited()
                ))],
                borrows_snapshot: true,
                borrow,
                walk,
            });
        }
        // A zero-parameter callback (`values.map(stubTrue)`) ignores every
        // supplied argument, so it is called with no arguments at all.
        let mut call_args = Vec::new();
        if self.has_columns(element_ty) && !function_ty.params.is_empty() {
            call_args.push(Self::walked_row(borrow).to_owned());
        } else if let Some(item_param_ty) = function_ty.params.first().copied() {
            // The element parameter is by shared reference whenever the elements are
            // themselves lists (`unzipWith`, `zipWith`, ...). The iteration binds
            // `item` as a reference already, so pass it straight through instead of
            // cloning a whole inner list per element. When the element type and the
            // parameter type differ a conversion still has to run, and its result is a
            // temporary whose lifetime Rust extends to the end of the statement.
            if self.callback_param_is_shared_reference(function_ty, 0, item_param_ty) {
                if element_ty == item_param_ty {
                    call_args.push("smelt_item".to_owned());
                } else {
                    call_args.push(format!(
                        "&({})",
                        self.rendered_at_type(
                            &RustExpr::path("smelt_item").cloned_value(),
                            element_ty,
                            item_param_ty,
                            &self.render_scope()
                        )?
                        .delimited()
                    ));
                }
            } else {
                call_args.push(
                    self.rendered_at_type(
                        &RustExpr::path("smelt_item").cloned_value(),
                        element_ty,
                        item_param_ty,
                        &self.render_scope(),
                    )?
                    .into_string(),
                );
            }
        }
        if let Some(index_param_ty) = function_ty.params.get(1).copied() {
            call_args.push(self.callback_index_expr(index_param_ty)?.into_string());
        }
        let needs_array_snapshot = function_ty.params.get(2).is_some();
        if needs_array_snapshot {
            let array_param_ty = function_ty.params.get(2).copied().ok_or_else(|| {
                EmitError::new("array callback snapshot requires an array parameter")
            })?;
            // The array argument is the JS third callback parameter. When the
            // callback takes it by shared reference, pass the snapshot by reference:
            // the snapshot itself is one copy per CALL, but `smelt_array.clone()`
            // here was one copy per ELEMENT.
            if self.callback_param_is_shared_reference(function_ty, 2, array_param_ty) {
                if list_ty == array_param_ty {
                    call_args.push("&smelt_array".to_owned());
                } else {
                    // A conversion has to run; its result is a temporary whose
                    // lifetime Rust extends to the end of the statement.
                    call_args.push(format!(
                        "&({})",
                        self.rendered_at_type(
                            &RustExpr::opaque("smelt_array.clone()"),
                            list_ty,
                            array_param_ty,
                            &self.render_scope()
                        )?
                        .delimited()
                    ));
                }
            } else {
                call_args.push(
                    self.rendered_at_type(
                        &RustExpr::path("smelt_array").cloned_value(),
                        list_ty,
                        array_param_ty,
                        &self.render_scope(),
                    )?
                    .into_string(),
                );
            }
        }
        let binds_array = needs_array_snapshot || borrow == ElementBorrow::Release;
        let (prefix, iter_text) = if binds_array {
            (
                format!(
                    "let smelt_array = {owned_list_text}; ",
                    owned_list_text = owned_list_text.named_for_a_look().delimited()
                ),
                walked_array(borrow),
            )
        } else {
            (
                String::new(),
                list_read_expr(&borrowed_list_text).into_string(),
            )
        };
        Ok(ListCallbackIterationParts {
            steps: String::new(),
            is_given: borrow == ElementBorrow::Release,
            has_holes: self.may_hold_holes(element_ty),
            prefix,
            iter_text,
            call_args,
            borrows_snapshot: binds_array,
            borrow,
            walk,
        })
    }

    /// The position `smelt_index` as the index parameter of a callback takes it.
    ///
    /// A JavaScript index is a `number`, and an integer where `IntegerRange`
    /// proved that the callback treats it as one.
    pub(super) fn callback_index_expr(&self, param_ty: TypeId) -> Result<RustExpr, EmitError> {
        let (value, source_ty) = match self.mir.types.get(param_ty) {
            Some(Type::FixedInt(smelt_hir::IntWidth::Usize)) => {
                return Ok(RustExpr::path("smelt_index"));
            }
            Some(Type::FixedInt(width)) => {
                return Ok(RustExpr::cast(format!(
                    "smelt_index as {}",
                    width.rust_name()
                )));
            }
            Some(Type::Int) => ("smelt_index as i64", Type::Int),
            _ => ("smelt_index as f64", Type::Float),
        };
        self.rendered_at_type(
            &RustExpr::cast(value),
            self.type_id(source_ty)?,
            param_ty,
            &self.render_scope(),
        )
    }

    /// Converts `Array.from({ length }, mapper)` into an indexed Rust loop.
    pub(super) fn list_from_length_map_expr(
        &self,
        length: &Operand,
        callback: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(
            self.mir.types.get(self.operand_ty(length)?),
            Some(Type::Int | Type::Float | Type::FixedInt(_))
        ) {
            return Err(EmitError::new("Array.from length must be numeric"));
        }
        let length_text = self.operand_expr(length)?;
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("Array.from mapper must be a function"));
        };
        if self.mir.types.get(dest_ty) != Some(&Type::List(function_ty.return_ty)) {
            return Err(EmitError::new(
                "Array.from mapper destination must be a list of callback results",
            ));
        }
        let closure_expr = self.called_callback_expr(callback)?;
        let unknown_ty = self.type_id(Type::Unknown)?;
        let mut call_args = Vec::new();
        if let Some(item_param_ty) = function_ty.params.first().copied() {
            call_args.push(self.callback_call_arg_expr(
                function_ty,
                0,
                item_param_ty,
                &self.rendered_at_type(
                    &self.carrier_expr(self.carrier()?, &RustExpr::atom("SmeltUnknown::Undefined")),
                    unknown_ty,
                    item_param_ty,
                    &self.render_scope(),
                )?,
            ));
        }
        if let Some(index_param_ty) = function_ty.params.get(1).copied() {
            call_args.push(self.callback_call_arg_expr(
                function_ty,
                1,
                index_param_ty,
                &self.callback_index_expr(index_param_ty)?,
            ));
        }
        let call_text = self.callback_invocation_expr(function_ty, &call_args.join(", "));
        Ok(RustExpr::atom(format!(
            "{{ let smelt_callback = {closure_expr}; let smelt_array_from_length = ({length_text} as f64).max(0.0).floor() as usize; (0..smelt_array_from_length).map(|smelt_index| {call_text}).collect::<Vec<_>>() }}",
            closure_expr = closure_expr.delimited(),
            length_text = length_text.as_cast_operand(),
            call_text = call_text.delimited()
        )))
    }

    /// Converts a length-only array allocation (`Array(n)`, `new Array(n)`,
    /// `Array.from({ length: n })`) into a Rust vector of `n` holes.
    ///
    /// JavaScript allocates a sparse array of LENGTH `n` here, not an empty one:
    /// `Array(3).length` is `3` and `Array(3)[0]` is `undefined`. Emitting an
    /// empty `vec![]` silently broke every consumer that drives a loop off
    /// `.length` (`fill`, `zip`, `unzip`) because the loop body never ran.
    ///
    /// A hole is materialised as the element type's missing value — exactly the
    /// value an out-of-range READ of that same list answers
    /// (`element_missing_value`), so construction and reads cannot
    /// disagree. That keeps a concrete element list concrete: `Array(3)` for a
    /// `Vec<f64>` allocates three `f64::default()` slots rather than erasing the
    /// list to `SmeltUnknown`.
    pub(super) fn list_from_length_expr(
        &self,
        length: &Operand,
        length_checked: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let Some(&Type::List(item_ty)) = self.mir.types.get(dest_ty) else {
            return Err(EmitError::new(
                "array length allocation destination must be a list",
            ));
        };
        if !matches!(
            self.mir.types.get(self.operand_ty(length)?),
            Some(Type::Int | Type::Float | Type::FixedInt(_))
        ) {
            return Err(EmitError::new("Array.from length must be numeric"));
        }
        let length_text = self.array_length_expr(length, length_checked)?;
        let hole_text = self.element_missing_value(item_ty)?;
        // Each slot evaluates the hole expression ONCE, rather than cloning one
        // hole `n` times with `vec![hole; n]`.
        //
        // `vec![x; n]` is `Clone`-based, and a Smelt reference value clones by
        // SHARING: since the shared-buffer change, `SmeltList`/`SmeltObject`/
        // `SmeltJsMap`/`SmeltJsSet` all bump an `Rc` and copy the stable `id`.
        // So `Array(n)` of a list-typed element produced n handles to ONE array,
        // carrying one JavaScript identity between them — `a[0].push(x)` would
        // have been visible through `a[1]`. Evaluating the hole per slot mints a
        // fresh buffer and a fresh `id` for each, which is what distinct array
        // elements are.
        //
        // Stated as one rule for every element type rather than switched on
        // whether this particular `Clone` shares: `(0..n).map(..).collect()` over
        // a `Range` is `TrustedLen`, so it pre-allocates and fills in a tight
        // loop, and a primitive hole costs nothing extra for the uniformity.
        Ok(RustExpr::atom(format!(
            "{{ let smelt_array_from_length = {length_text}; (0..smelt_array_from_length).map(|_| {hole_text}).collect::<Vec<_>>() }}",
            length_text = length_text.delimited(),
            hole_text = hole_text.delimited()
        )))
    }

    /// An empty list with room for `capacity` elements: the
    /// [`Rvalue::ListWithCapacity`] MIR substitutes for a length allocation
    /// whose every slot is written in order before it is read. The capacity is
    /// the length the allocation would have had, computed the same way.
    pub(super) fn list_with_capacity_expr(
        &self,
        capacity: &Operand,
        capacity_checked: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if !matches!(self.mir.types.get(dest_ty), Some(Type::List(_))) {
            return Err(EmitError::new(
                "reserved list allocation destination must be a list",
            ));
        }
        if !matches!(
            self.mir.types.get(self.operand_ty(capacity)?),
            Some(Type::Int | Type::Float | Type::FixedInt(_))
        ) {
            return Err(EmitError::new("list capacity must be numeric"));
        }
        let capacity_text = self.array_length_expr(capacity, capacity_checked)?;
        Ok(RustExpr::atom(format!(
            "Vec::with_capacity({})",
            capacity_text.delimited()
        )))
    }

    /// The number of elements an array of `length` has, as a `usize`: `length`
    /// rounded into range, or, where JavaScript throws for one that is no array
    /// length, checked to be one.
    pub(super) fn array_length_expr(
        &self,
        length: &Operand,
        checked: bool,
    ) -> Result<RustExpr, EmitError> {
        if checked {
            return Ok(RustExpr::cast(format!(
                "smelt_array_length({}) as usize",
                self.float_operand_expr(length)?.delimited()
            )));
        }
        // An integer `IntegerRange` proved to be a length already.
        match self.mir.types.get(self.operand_ty(length)?) {
            Some(Type::FixedInt(smelt_hir::IntWidth::Usize)) => return self.operand_expr(length),
            Some(Type::FixedInt(_)) => {
                return Ok(RustExpr::cast(format!(
                    "{} as usize",
                    self.operand_expr(length)?.as_cast_operand()
                )));
            }
            _ => {}
        }
        Ok(RustExpr::cast(format!(
            "({} as f64).max(0.0).floor() as usize",
            self.operand_expr(length)?.as_cast_operand()
        )))
    }

    /// [`Rvalue::ArrayLength`]: `length`, checked to be one an array can have,
    /// at the type of `dest_ty`.
    pub(super) fn checked_array_length_expr(
        &self,
        length: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let width = match self.mir.types.get(dest_ty) {
            Some(Type::FixedInt(smelt_hir::IntWidth::Usize)) => {
                return self.array_length_expr(length, true);
            }
            Some(Type::FixedInt(width)) => Some(width.rust_name()),
            _ => None,
        };
        let checked = format!(
            "smelt_array_length({})",
            self.float_operand_expr(length)?.delimited()
        );
        Ok(match width {
            Some(name) => RustExpr::cast(format!("{checked} as {name}")),
            None => RustExpr::atom(checked),
        })
    }

    /// Converts an array reduce callback into Rust `fold` text.
    ///
    /// The emitted `fold` threads the accumulator through as `acc: dest_ty` and
    /// invokes the callback with only as many of `(acc, item, index, array)` as
    /// the callback declares — a JS `reduce` callback commonly takes fewer than
    /// the four arguments the runtime supplies (e.g. a named `step(acc, x)` or an
    /// arrow `(acc, value) => …`). Each supplied argument is coerced to the
    /// callback parameter's type, and the callback result is coerced back to the
    /// accumulator type `dest_ty` through the shared coercion seam, so a callback
    /// whose declared return type merely reconciles with (rather than equals) the
    /// accumulator — a concrete-union member, an optional/`unknown` widening —
    /// still folds into a value the next step accepts. The frontend
    /// (`lower_list_reduce`) picks `dest_ty` so this reconciliation is statically
    /// valid; here we only render the arity- and type-matched call.
    ///
    /// `from_right` renders `Array.prototype.reduceRight`: the same fold over the
    /// `enumerate()`d elements reversed with `.rev()`, so elements are visited
    /// from the last index down while each callback still receives its original
    /// index, and a seedless fold starts from the LAST element.
    pub(super) fn list_reduce_expr(
        &self,
        list: &Operand,
        initial: Option<&Operand>,
        callback: &Operand,
        from_right: bool,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // Index of the position among the arguments a reducer is given.
        const INDEX_ARG_INDEX: usize = 2;
        // Index of the JS fourth callback argument (the receiver array) inside
        // `candidate_args` below. Named so the by-reference binding and the argument
        // rendering agree on which position is already a reference.
        const ARRAY_ARG_INDEX: usize = 3;
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(list_element_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("array reduce receiver must be a list"));
        };
        let element_ty = *list_element_ty;
        let Some(Type::Function(function_ty)) = self.mir.types.get(self.operand_ty(callback)?)
        else {
            return Err(EmitError::new("array reduce callback must be a function"));
        };
        let callback_return_ty = function_ty.return_ty;
        // The four values the JS runtime would pass, paired with the source type
        // of the Rust expression that produces each. Only the leading prefix the
        // callback actually declares is forwarded (and coerced) below.
        // The index is a position, which `callback_index_expr` renders.
        let candidate_args: [(&str, TypeId); 4] = [
            ("smelt_acc", dest_ty),
            ("smelt_item", element_ty),
            ("smelt_index", self.type_id(Type::Float)?),
            ("smelt_array", list_ty),
        ];
        // Whether the callback declares the array parameter by shared reference.
        // When it does, the fold body binds the borrow itself rather than a per-element
        // deep copy of the whole list — the quadratic cost
        // `callback_param_is_shared_reference` exists to remove.
        let array_by_ref = function_ty
            .params
            .get(ARRAY_ARG_INDEX)
            .copied()
            .is_some_and(|param_ty| {
                self.callback_param_is_shared_reference(function_ty, ARRAY_ARG_INDEX, param_ty)
                    && param_ty == list_ty
            });
        let is_row = self.has_columns(element_ty);
        let borrow = self.walk_borrow(list, callback);
        let mut call_args = Vec::with_capacity(function_ty.params.len());
        for (index, param_ty) in function_ty.params.iter().copied().enumerate() {
            let Some((value_text, source_ty)) = candidate_args.get(index).copied() else {
                return Err(EmitError::new(
                    "array reduce callback declares more parameters than reduce supplies",
                ));
            };
            if is_row && value_text == "smelt_item" {
                // The items of a list that is not made are records of their own.
                let is_made = list.local().is_none_or(|local| !self.is_passed_on(local));
                let held = if is_made {
                    borrow
                } else {
                    ElementBorrow::Release
                };
                call_args.push(Self::walked_row(held).to_owned());
                continue;
            }
            if index == INDEX_ARG_INDEX {
                let position = self.callback_index_expr(param_ty)?;
                call_args.push(
                    self.callback_call_arg_expr(function_ty, index, param_ty, &position)
                        .into_string(),
                );
                continue;
            }
            if self.callback_param_is_shared_reference(function_ty, index, param_ty) {
                // A mapped parameter (`Partial<T>`) is stored as its base.
                if source_ty != self.mir.types.stored(param_ty) {
                    // A conversion has to run; its result is a temporary whose
                    // lifetime Rust extends to the end of the statement.
                    call_args.push(format!(
                        "&({})",
                        self.rendered_at_type(
                            &RustExpr::path(value_text),
                            source_ty,
                            param_ty,
                            &self.render_scope()
                        )?
                        .delimited()
                    ));
                } else if index == ARRAY_ARG_INDEX && array_by_ref {
                    // The array position is already bound as a reference (see
                    // `callback_array_text`).
                    call_args.push(value_text.to_owned());
                } else {
                    // The other fold-body bindings are owned, so they are borrowed
                    // here at the call.
                    call_args.push(format!("&{value_text}"));
                }
                continue;
            }
            call_args.push(
                self.rendered_at_type(
                    &RustExpr::path(value_text),
                    source_ty,
                    param_ty,
                    &self.render_scope(),
                )?
                .into_string(),
            );
        }
        if let Some(initial_operand) = initial
            && self.operand_ty(initial_operand)? != dest_ty
        {
            return Err(EmitError::new(
                "array reduce initial value and callback result must match the destination type",
            ));
        }
        let callback_closure = self.called_callback_expr(callback)?;
        // Coerce the callback result to the accumulator type so a reconcilable
        // (but not identical) return type still produces the next `acc` value.
        let call_expr = self.callback_invocation_expr(function_ty, &call_args.join(", "));
        // A fallible (`may_throw`) reducer returns `Result<_, Box<dyn Error>>`,
        // but the fold threads its inner value as the next accumulator: unwrap
        // it through the panic channel, as the other list callbacks do, so a
        // throw still reaches the enclosing `catch` (a locale whose
        // `formatDistance` throws, in date-fns' specs). Before, the `Result`
        // was handed back as the accumulator (E0308).
        let callback_result = if self.function_value_call_is_fallible(function_ty) {
            RustExpr::atom(format!(
                "({call_expr}).unwrap_or_else(|smelt_error: {ERROR_BOX}| smelt_panic_throw(smelt_error))",
                call_expr = call_expr.delimited()
            ))
        } else {
            call_expr
        };
        let callback_result_text = self.rendered_at_type(
            &callback_result,
            callback_return_ty,
            dest_ty,
            &self.render_scope(),
        )?;
        let callback_closure = callback_closure.delimited();
        let callback_text = callback_result_text.delimited();
        let takes_index = function_ty.params.len() > INDEX_ARG_INDEX;
        if let Some(chain) = self.chain_for(list, !takes_index)? {
            return self.chain_reduce_expr(
                &chain,
                callback_closure,
                initial,
                takes_index,
                callback_text,
            );
        }
        // `operand_borrow_expr` is this borrow, plus the shared-capture guard the
        // hand-rolled version lacked (see its doc comment).
        let borrowed_list_text = self.operand_borrow_expr(list)?;
        // A callback that does not take it gets no copy of the handle per element.
        let bind_array = |array: &str| {
            if function_ty.params.len() > ARRAY_ARG_INDEX {
                format!("let smelt_array = {array}; ")
            } else {
                String::new()
            }
        };
        // `fold` borrows the receiver for the duration of iteration. JavaScript
        // also supplies that receiver as the callback's fourth array argument. A
        // callback that takes it by value owns its argument, so each invocation must
        // clone it even when MIR classified the original receiver operand as a final
        // `Move`; a callback that takes it by shared reference binds the same borrow
        // the fold is already iterating, and no copy happens at all.
        let callback_array_text = bind_array(&if array_by_ref {
            format!(
                "&{borrowed_list_text}",
                borrowed_list_text = borrowed_list_text.tight()
            )
        } else {
            format!(
                "{borrowed_list_text}",
                borrowed_list_text = borrowed_list_text.cloned_value().tight()
            )
        });
        if borrow == ElementBorrow::Release {
            // The reducer may write the array: each element is read when its
            // turn comes, and no borrow is held while the reducer runs.
            let array = self.operand_expr(list)?;
            let array_argument = bind_array(if array_by_ref {
                "&smelt_array"
            } else {
                "smelt_array.clone()"
            });
            let (first, seed) = match initial {
                Some(initial_operand) => (String::new(), self.operand_expr(initial_operand)?),
                None if dest_ty == element_ty => (
                    "let (_, smelt_first) = smelt_entries.next().expect(\"Reduce of empty array with no initial value\"); ".to_owned(),
                    RustExpr::path("smelt_first"),
                ),
                None => {
                    return Err(EmitError::new(
                        "array reduce without an initial value must produce the element type",
                    ));
                }
            };
            let direction = if from_right { ".rev()" } else { "" };
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_callback = {callback_closure}; let smelt_array = {array}; let mut smelt_entries = smelt_array.visit_entries(){direction}; {first}let smelt_value = smelt_entries.fold({seed}, |smelt_acc, (smelt_index, smelt_item)| {{ {array_argument}{callback_text} }}); smelt_value }}",
                array = array.named_for_a_look().delimited(),
                seed = seed.delimited()
            )));
        }
        let list_read = list_read_expr(&borrowed_list_text);
        let direction = if from_right { ".rev()" } else { "" };
        if let Some(initial_operand) = initial {
            let initial_text = self.operand_expr(initial_operand)?;
            let copied_item = if is_row {
                ""
            } else {
                "let smelt_item = (*smelt_item).clone(); "
            };
            Ok(RustExpr::atom(format!(
                "{{ let smelt_callback = {callback_closure}; {list_read}.iter().enumerate(){direction}.fold({initial_text}, |smelt_acc, (smelt_index, smelt_item)| {{ {copied_item}{callback_array_text}{callback_text} }}) }}",
                list_read = list_read.tight(),
                initial_text = initial_text.delimited()
            )))
        } else if dest_ty == element_ty {
            let (handle, reduced) = self.list_read_past_statement(list)?;
            Ok(RustExpr::atom(format!(
                "{{ let smelt_callback = {callback_closure}; {handle}let smelt_reduce_items = {list_read}; let mut smelt_reduce_items = smelt_reduce_items.iter().enumerate(){direction}; let (_, smelt_first) = smelt_reduce_items.next().expect(\"Reduce of empty array with no initial value\"); smelt_reduce_items.fold(smelt_first.clone(), |smelt_acc, (smelt_index, smelt_item)| {{ let smelt_item = (*smelt_item).clone(); {callback_array_text}{callback_text} }}) }}",
                list_read = reduced.delimited()
            )))
        } else {
            Err(EmitError::new(
                "array reduce without an initial value must produce the element type",
            ))
        }
    }

    /// `reduce` over the items of a list that is not made: `next` is the expression for
    /// the value after `smelt_acc` and `smelt_item`.
    fn chain_reduce_expr(
        &self,
        chain: &ListChain,
        callback: &str,
        initial: Option<&Operand>,
        takes_index: bool,
        next: &str,
    ) -> Result<RustExpr, EmitError> {
        // `reduce` does not call its callback for a hole either.
        let (entry, skip) = match (takes_index, chain.has_holes) {
            (true, true) => (
                "(smelt_index, smelt_item)",
                ".enumerate().filter(|smelt_entry| !smelt_is_number_hole(smelt_entry.1))",
            ),
            (true, false) => ("(smelt_index, smelt_item)", ".enumerate()"),
            (false, true) => (
                "smelt_item",
                ".filter(|smelt_item| !smelt_is_number_hole(*smelt_item))",
            ),
            (false, false) => ("smelt_item", ""),
        };
        let entries = format!("{}{skip}", chain.owned_items());
        let folded = match (initial, takes_index) {
            (Some(initial), _) => format!(
                "{entries}.fold({}, |smelt_acc, {entry}| {next})",
                self.operand_expr(initial)?.delimited()
            ),
            (None, false) => {
                format!("{entries}.reduce(|smelt_acc, {entry}| {next}).expect({EMPTY_REDUCE:?})")
            }
            // The index goes along with the value so far, which does not read it.
            (None, true) => format!(
                "{entries}.reduce(|(_, smelt_acc), {entry}| (smelt_index, {next})).expect({EMPTY_REDUCE:?}).1"
            ),
        };
        Ok(chain.answering(&format!("let {CALLBACK} = {callback}; {folded}")))
    }

    /// Converts a list count operation to Rust text.
    pub(super) fn list_count_expr(
        &self,
        list: &Operand,
        item: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list count receiver must be a list"));
        };
        let own_search = self.member_search(&RustExpr::path("smelt_item"), *item_ty, item)?;
        if own_search.is_none() && self.operand_ty(item)? != *item_ty {
            return Err(EmitError::new(
                "list count item must match the list element type",
            ));
        }
        if !matches!(self.mir.types.get(dest_ty), Some(Type::Int)) {
            return Err(EmitError::new("list count destination must be int"));
        }
        // Read by borrow: every use below is an `.iter()` receiver, reading the
        // list's shared backing buffer.
        let list_text = self.compared_items_expr(&self.operand_borrow_expr(list)?);
        let item_text = self.operand_expr(item)?;
        if let Some((needle, matches)) = own_search {
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_needle = {needle}; {list_text}.iter().filter(|smelt_item| {matches}).count() as i64 }}",
                list_text = list_text.tight()
            )));
        }
        if self.list_item_uses_same_value_zero(*item_ty) {
            if self.mir.types.get(*item_ty) == Some(&Type::Float) {
                return Ok(RustExpr::atom(format!(
                    "{{ let smelt_needle = {item_text}; {list_text}.iter().filter(|smelt_item| **smelt_item == smelt_needle || (smelt_item.is_nan() && smelt_needle.is_nan())).count() as i64 }}",
                    item_text = item_text.delimited(),
                    list_text = list_text.tight()
                )));
            }
            let is_needle = self.is_same_item(*item_ty, "(*smelt_item)", "&smelt_needle")?;
            return Ok(RustExpr::atom(format!(
                "{{ let smelt_needle = {item_text}; {list_text}.iter().filter(|smelt_item| {is_needle}).count() as i64 }}",
                item_text = item_text.delimited(),
                list_text = list_text.tight()
            )));
        }
        let (binding, needle) = search_needle(&item_text);
        Ok(in_block(
            &binding,
            RustExpr::opaque(format!(
                "{list_text}.iter().filter(|smelt_item| *smelt_item == {needle}).count() as i64",
                list_text = list_text.tight()
            )),
        ))
    }

    /// Converts a numeric list sum operation to Rust text.
    /// Converts a numeric list sum operation to Rust text.
    /// Converts a numeric list sum operation to Rust text.
    /// Converts a numeric list sum operation to Rust text.
    pub(super) fn list_sum_expr(
        &self,
        list: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list sum receiver must be a list"));
        };
        if dest_ty != *item_ty {
            return Err(EmitError::new(
                "list sum destination must match the list element type",
            ));
        }
        match self.mir.types.get(*item_ty) {
            Some(Type::Int) => Ok({
                let receiver = list_read_expr(&self.operand_expr(list)?);
                RustExpr::atom_on(
                    &receiver,
                    format!(
                        "{receiver}.iter().copied().sum::<i64>()",
                        receiver = receiver.tight()
                    ),
                )
            }),
            // A Python `int` sum is exact at every magnitude.
            Some(Type::PyInt) => Ok({
                let receiver = list_read_expr(&self.operand_expr(list)?);
                RustExpr::atom_on(
                    &receiver,
                    format!(
                        "{receiver}.iter().sum::<SmeltPyInt>()",
                        receiver = receiver.tight()
                    ),
                )
            }),
            // CPython's `sum` of floats is Neumaier's compensated sum: it
            // carries the rounding error of each addition and adds it back
            // once at the end (unless it is not finite), so
            // `sum([0.1, 0.2, 0.3])` is `0.6`, not the naive `0.6000000000000001`.
            Some(Type::Float) => Ok({
                let receiver = list_read_expr(&self.operand_expr(list)?);
                RustExpr::atom_on(
                    &receiver,
                    format!(
                        "{{ let (smelt_total, smelt_error) = {receiver}.iter().copied().fold((0.0_f64, 0.0_f64), |(smelt_total, smelt_error), smelt_item| {{ let smelt_next = smelt_total + smelt_item; let smelt_lost = if smelt_total.abs() >= smelt_item.abs() {{ (smelt_total - smelt_next) + smelt_item }} else {{ (smelt_item - smelt_next) + smelt_total }}; (smelt_next, smelt_error + smelt_lost) }}); if smelt_error != 0.0 && smelt_error.is_finite() {{ smelt_total + smelt_error }} else {{ smelt_total }} }}",
                        receiver = receiver.tight()
                    ),
                )
            }),
            _ => Err(EmitError::new("list sum supports int and float lists")),
        }
    }

    /// Converts a boolean list fold operation to Rust text.
    /// Converts a boolean list fold operation to Rust text.
    /// Converts a boolean list fold operation to Rust text.
    /// Converts a boolean list fold operation to Rust text.
    pub(super) fn list_bool_fold_expr(
        &self,
        op: smelt_hir::BoolFoldOp,
        list: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let list_ty = self.operand_ty(list)?;
        let Some(Type::List(item_ty)) = self.mir.types.get(list_ty) else {
            return Err(EmitError::new("list boolean fold receiver must be a list"));
        };
        if !matches!(self.mir.types.get(*item_ty), Some(Type::Bool)) {
            return Err(EmitError::new(
                "list boolean fold supports boolean lists only",
            ));
        }
        let method_name = match op {
            smelt_hir::BoolFoldOp::All => "all",
            smelt_hir::BoolFoldOp::Any => "any",
        };
        Ok({
            let receiver = list_read_expr(&self.operand_expr(list)?);
            receiver.postfix(format!(
                ".iter().copied().{method_name}(|smelt_value| smelt_value)"
            ))
        })
    }

    // Sorted-list helpers continue in `list_ordering.rs`.

    /// `concat` of two lists, at the destination type.
    pub(super) fn list_concat_at_dest_expr(
        &self,
        left: &Operand,
        right: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some(items) = self.list_concat_of_records_expr(left, right, dest_ty)? {
            return Ok(items);
        }
        let text = self.list_concat_expr(left, right)?;
        let source_ty = self.concat_result_list_ty(left, right)?;
        self.rendered_at_type(&text, source_ty, dest_ty, &self.render_scope())
    }

    /// `[...left, ...right]` at a list of the record type `dest_ty` holds, where
    /// a side is a list of another record type: each element enters the new array
    /// as the record that type sees it as. `None` for any other pair.
    fn list_concat_of_records_expr(
        &self,
        left: &Operand,
        right: &Operand,
        dest_ty: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let record = |ty: TypeId| match self.mir.types.get(ty) {
            Some(Type::List(item)) => {
                matches!(self.mir.types.get(*item), Some(Type::Class { .. })).then_some(*item)
            }
            _ => None,
        };
        let (left_ty, right_ty) = (self.operand_ty(left)?, self.operand_ty(right)?);
        let (Some(item), Some(left_item), Some(right_item)) =
            (record(dest_ty), record(left_ty), record(right_ty))
        else {
            return Ok(None);
        };
        if left_item == right_item
            || self.has_dynamic_shape(left_ty)
            || self.has_dynamic_shape(right_ty)
            || self.has_dynamic_shape(dest_ty)
        {
            return Ok(None);
        }
        let left_items = self.concat_operand_items(left, left_item, item)?;
        let right_items = self.concat_operand_items(right, right_item, item)?;
        Ok(Some(left_items.postfix(format!(
            ".chain({right_items}).collect::<SmeltList<_>>()",
            right_items = right_items.delimited()
        ))))
    }

    /// One erased `concat` argument.
    ///
    /// One erased `concat` argument, normalized by JavaScript's
    /// `IsConcatSpreadable` rule. The argument's static type does not say
    /// whether it is an array, so the array-vs-scalar choice happens at
    /// runtime in the prelude helper rather than being guessed here.
    pub(super) fn concat_spread_expr(&self, value: &Operand) -> Result<RustExpr, EmitError> {
        let value_ty = self.operand_ty(value)?;
        let value_text = self.erase_rendered(&self.operand_expr(value)?, value_ty)?;
        Ok(RustExpr::chain(format!(
            "smelt_concat_spread({value_text})",
            value_text = value_text.delimited()
        )))
    }

    /// `indexOf`-style search, at the destination type.
    pub(super) fn list_search_at_dest_expr(
        &self,
        op: smelt_hir::ListSearchOp,
        list: &Operand,
        item: &Operand,
        from_index: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let found = self.list_search_expr(op, list, item, from_index)?;
        let text = self.where_sought(list, item, found, &RustExpr::atom("-1.0"))?;
        let float_ty = self.type_id(Type::Float)?;
        self.rendered_at_type(&text, float_ty, dest_ty, &self.render_scope())
    }
}
