//! Emission of a Python memoized function's store: `@functools.cache` and
//! `@functools.lru_cache`.
//!
//! The frontend (`smelt-frontend-py`, `lowering/functools.rs`) rewrites a
//! memoized `def f` into the undecorated body under a hidden name and a
//! wrapper `f` that consults the store through three operations,
//! `PyMemoContains`, `PyMemoGet` and `PyMemoStore`. The store is what a Rust
//! port written by hand keeps for a memoized function: a function-local
//! `thread_local!` cell holding a typed map from the argument values to the
//! result,
//!
//! ```text
//! fn fib(n: SmeltPyInt) -> .. {
//!     thread_local! {
//!         static SMELT_PY_MEMO: RefCell<SmeltPyCache<SmeltPyInt, SmeltPyInt>> = ..;
//!     }
//!     ..
//! }
//! ```
//!
//! a `SmeltPyCache` (a `HashMap`) for an unbounded cache and a
//! `SmeltPyLruCache` (the `lru` crate's O(1) LRU) for `maxsize=n`, both in the
//! runtime's `py_memo.rs`. Declaring it inside the wrapper scopes it to the one
//! function that owns it, so it needs no crate-unique name; a `thread_local!`
//! gives every generated `#[test]` thread a fresh cache, as each test process
//! starts with one. Each operation borrows the cell for its own call only, so
//! no borrow is held across the body's (recursive) call.

use smelt_hir::{PyMemoCache, Type, TypeId};
use smelt_mir::{Operand, Rvalue};

use super::{EmitError, FunctionEmitter};
use crate::rust::RustExpr;

/// The name of a wrapper's store. Function-local, so one name serves every
/// memoized function.
const STORE: &str = "SMELT_PY_MEMO";

/// One `PyMemo*` operation, as [`FunctionEmitter::py_memo_expr`] renders it.
#[derive(Debug, Clone, Copy)]
pub(super) enum PyMemoAccess<'a> {
    /// Whether the store holds a result for the key.
    Contains,
    /// The result the store holds for the key (a hit).
    Get,
    /// Store the result the body returned for the key.
    Store(&'a Operand),
}

impl FunctionEmitter<'_> {
    /// The `thread_local!` declaration of this function's memo store, or
    /// `None` when the function reads no store.
    ///
    /// The store's key type is the key operand's type (the parameter's type,
    /// or the tuple of them) and its value type the function's result type
    /// each operation carries. A function reads at most one store: the
    /// frontend emits one wrapper per memoized function, and two stores in one
    /// body is a lowering bug, reported rather than merged.
    pub(super) fn py_memo_store_declaration(&self) -> Result<Option<String>, EmitError> {
        let mut found: Option<(&PyMemoCache, TypeId, TypeId)> = None;
        for block in &self.function.blocks {
            for statement in &block.statements {
                let Some(
                    Rvalue::PyMemoContains {
                        key,
                        cache,
                        value_ty,
                    }
                    | Rvalue::PyMemoGet {
                        key,
                        cache,
                        value_ty,
                    }
                    | Rvalue::PyMemoStore {
                        key,
                        cache,
                        value_ty,
                        ..
                    },
                ) = statement.value()
                else {
                    continue;
                };
                let key_ty = self.operand_ty(key)?;
                match found {
                    None => found = Some((cache, key_ty, *value_ty)),
                    Some((seen, seen_key, seen_value))
                        if seen == cache && seen_key == key_ty && seen_value == *value_ty => {}
                    Some(_) => {
                        return Err(EmitError::new("a function reads two different memo stores"));
                    }
                }
            }
        }
        let Some((cache, key_ty, value_ty)) = found else {
            return Ok(None);
        };
        let key = self.rendered_type(key_ty)?.into_string();
        let value = self.rendered_type(value_ty)?.into_string();
        let (store_ty, init) = match cache.capacity {
            None => (
                format!("SmeltPyCache<{key}, {value}>"),
                "SmeltPyCache::new()".to_owned(),
            ),
            Some(maxsize) => {
                let entries = usize::try_from(maxsize).map_err(|error| {
                    EmitError::new(format!(
                        "lru_cache maxsize {maxsize} does not fit the target's usize: {error}"
                    ))
                })?;
                (
                    format!("SmeltPyLruCache<{key}, {value}>"),
                    format!("SmeltPyLruCache::new({entries})"),
                )
            }
        };
        Ok(Some(format!(
            "    thread_local! {{\n        static {STORE}: ::std::cell::RefCell<{store_ty}> = ::std::cell::RefCell::new({init});\n    }}\n"
        )))
    }

    /// One read or write of this function's memo store (see the module docs);
    /// `bounded` says whether the store is an LRU.
    ///
    /// The key is borrowed for a lookup and moved into a store; the value is
    /// cloned out of the store on a hit, which for a Python object is a
    /// handle to the same object, as `CPython` returns the cached object
    /// itself.
    pub(super) fn py_memo_expr(
        &self,
        access: PyMemoAccess<'_>,
        bounded: bool,
        key: &Operand,
        value_ty: TypeId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dest = self.mir.types.get(dest_ty);
        let text = match access {
            PyMemoAccess::Contains => {
                if !matches!(dest, Some(Type::Bool)) {
                    return Err(EmitError::new("a memo lookup answers a bool"));
                }
                let key_text = self.operand_borrow_expr(key)?;
                format!(
                    "{STORE}.with_borrow(|smelt_memo| smelt_memo.contains(&{}))",
                    key_text.tight()
                )
            }
            PyMemoAccess::Get => {
                if dest_ty != value_ty {
                    return Err(EmitError::new(
                        "a memo hit is read at the function's result type",
                    ));
                }
                let key_text = self.operand_borrow_expr(key)?;
                // A bounded hit refreshes recency, so it borrows the store
                // mutably; an unbounded one only reads.
                let borrow = if bounded {
                    "with_borrow_mut"
                } else {
                    "with_borrow"
                };
                format!(
                    "{STORE}.{borrow}(|smelt_memo| smelt_memo.hit(&{}))",
                    key_text.tight()
                )
            }
            PyMemoAccess::Store(value) => {
                if !matches!(dest, Some(Type::None(_))) || self.operand_ty(value)? != value_ty {
                    return Err(EmitError::new(
                        "a memo store takes the function's result and answers None",
                    ));
                }
                let key_text = self.operand_expr(key)?;
                let value_text = self.operand_expr(value)?;
                format!(
                    "{STORE}.with_borrow_mut(|smelt_memo| smelt_memo.store({}, {}))",
                    key_text.delimited(),
                    value_text.delimited()
                )
            }
        };
        Ok(RustExpr::chain(text))
    }
}
