//! Which operations run a Python class's own `==`.
//!
//! `item in items`, `items.index(item)` and `[item] == items` ask the `__eq__`
//! of what they compare, and a dict or a set the `__hash__` of a key as well.
//! They are source code, so inside a `try` such an operation needs the handler's
//! unwind edge like a call.

use std::collections::HashSet;

use smelt_hir::{
    ClassProtocol, Field, Item, ItemId, Language, PyNumericOp, Span, Symbol, Type, TypeId,
};

use super::{LowerError, LoweringCtx};
use crate::{GlobalProjection, Operand, Place, Rvalue};

impl LoweringCtx<'_> {
    /// Places an operation that may run a class's `==` or `hash()` where
    /// nothing else in it can throw.
    pub(super) fn place_comparison(
        &mut self,
        ty: TypeId,
        span: Span,
        value: Rvalue,
    ) -> Result<Operand, LowerError> {
        if self.asks_equality_method(&value, ty) {
            self.place_source_call_op(ty, span, value)
        } else {
            self.assign_temp(ty, span, value)
        }
    }

    /// Stores `value` in the entry of a dict `place` names, when an enclosing
    /// `try` takes what the store can raise: finding the entry runs source code,
    /// or the dict may be a `TypedDict` by another name, which refuses a value of
    /// another type. Answers whether it did.
    pub(super) fn store_keyed_entry(
        &mut self,
        place: &Place,
        value: &Rvalue,
        span: Span,
    ) -> Result<bool, LowerError> {
        if self.current_exception_handler().is_none() {
            return Ok(false);
        }
        let (dict_ty, key, global) = match place {
            Place::Index { base, index, .. } => {
                let at = usize::try_from(base.0).unwrap_or(usize::MAX);
                (
                    self.function.locals.get(at).map(|decl| decl.ty),
                    index,
                    None,
                )
            }
            Place::Global {
                base,
                projection: GlobalProjection::Index { index, .. },
            } => (self.global_type(*base), index, Some(*base)),
            Place::Local(_) | Place::Field { .. } | Place::Global { .. } => return Ok(false),
        };
        let Some(ty) = dict_ty else {
            return Ok(false);
        };
        let Some(&Type::Dict(key_ty, held_ty)) = self.krate.types.get(ty) else {
            return Ok(false);
        };
        if !self.may_be_typed_dict(key_ty)
            && !self.may_have_no_hash(key_ty, &mut HashSet::new())
            && !self.compares_one_of(key_ty, &self.asked_classes(), &mut HashSet::new())
        {
            return Ok(false);
        }
        let stored = if let Rvalue::Use(stored) = value {
            stored.clone()
        } else {
            self.assign_temp(held_ty, span, value.clone())?
        };
        // Such a dict is a handle: the global's own store is written through it.
        let dict = match (global, place) {
            (Some(at), _) => self.assign_temp(ty, span, Rvalue::GlobalGet { global: at })?,
            (None, Place::Index { base, .. }) => Operand::Copy(Place::Local(*base)),
            (None, _) => return Ok(false),
        };
        let store = Rvalue::DictSet {
            dict,
            key: (**key).clone(),
            value: stored,
        };
        self.place_source_call_op(ty, span, store)?;
        Ok(true)
    }

    /// Whether a dict with keys of type `key` can be one the program also reads
    /// as a `TypedDict`, whose keys are texts.
    fn may_be_typed_dict(&self, key: TypeId) -> bool {
        let is_text = !matches!(
            self.krate.types.get(key),
            Some(
                Type::PyInt
                    | Type::Int
                    | Type::Float
                    | Type::Bool
                    | Type::Tuple(_)
                    | Type::Class { .. }
            )
        );
        is_text
            && self.krate.items.iter().any(|item| {
                matches!(item, Item::Class(class) if class.protocols.iter().any(|protocol| {
                    matches!(protocol, ClassProtocol::PyTypedDict { dynamic: Some(_), .. })
                }))
            })
    }

    /// Whether `value`, of type `ty`, compares instances whose class answers with a
    /// method, or hashes a value that may have no hash, where an enclosing `try`
    /// takes what it raises.
    pub(super) fn asks_equality_method(&self, value: &Rvalue, ty: TypeId) -> bool {
        if self.current_exception_handler().is_none() || !compares_values(value) {
            return false;
        }
        let asked = self.asked_classes();
        // A key of no static type may be a list, which raises with no class
        // of the program involved.
        if asked.is_empty() && !hashes_values(value) {
            return false;
        }
        let hashes = hashes_values(value);
        // A new set or dict of such keys, whatever it is made of.
        let mut is_asked = hashes && self.keys_may_have_no_hash(ty);
        value.reads(|operand| {
            is_asked |= match operand.place() {
                Some(
                    Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. },
                ) => usize::try_from(base.0)
                    .ok()
                    .and_then(|index| self.function.locals.get(index))
                    .is_some_and(|decl| {
                        hashes && self.keys_may_have_no_hash(decl.ty)
                            || self.compares_one_of(decl.ty, &asked, &mut HashSet::new())
                    }),
                Some(Place::Global { .. }) => true,
                None => false,
            };
        });
        is_asked
    }

    /// The type of the mutable global at `index` of [`crate::Mir::globals`].
    fn global_type(&self, index: u32) -> Option<TypeId> {
        self.krate.items.iter().enumerate().find_map(|(at, item)| {
            let Item::MutableGlobal(global) = item else {
                return None;
            };
            let id = ItemId(u32::try_from(at).ok()?);
            (self.global_ids.get(&id) == Some(&index)).then_some(global.ty)
        })
    }

    /// The classes that answer `==` or `hash()` with a method.
    fn asked_classes(&self) -> HashSet<Symbol> {
        self.krate
            .items
            .iter()
            .filter_map(|item| {
                let Item::Class(class) = item else {
                    return None;
                };
                class
                    .protocols
                    .iter()
                    .any(is_equality)
                    .then_some(class.name)
            })
            .collect()
    }

    /// Whether a key of a dict or a set of type `ty` may be, or hold, a Python
    /// container, which has no hash.
    fn keys_may_have_no_hash(&self, ty: TypeId) -> bool {
        matches!(self.krate.types.get(ty), Some(Type::Dict(key, _) | Type::Set(key))
            if self.may_have_no_hash(*key, &mut HashSet::new()))
    }

    /// Whether a value of type `ty` may be, or hold, a Python container. A
    /// frozen set counts as one, by the set it is stored as.
    fn may_have_no_hash(&self, ty: TypeId, seen: &mut HashSet<TypeId>) -> bool {
        if self.function.language != Language::Python || !seen.insert(ty) {
            return false;
        }
        match self.krate.types.get(ty) {
            Some(Type::List(_) | Type::Dict(..) | Type::Set(_)) => true,
            Some(Type::Optional(inner, _)) => self.may_have_no_hash(*inner, seen),
            Some(Type::Tuple(items) | Type::Union(items)) => {
                items.iter().any(|item| self.may_have_no_hash(*item, seen))
            }
            Some(Type::Class { name, args }) => {
                let library = self.krate.symbols.get(*name);
                library.is_some_and(smelt_stdlib::is_unhashable_py_class)
                    || args.iter().any(|item| self.may_have_no_hash(*item, seen))
                    || self
                        .fields_of(*name)
                        .iter()
                        .any(|field| self.may_have_no_hash(field.ty, seen))
            }
            _ => false,
        }
    }

    /// The fields that the class of the program named `class` declares.
    fn fields_of(&self, class: Symbol) -> &[Field] {
        self.krate
            .items
            .iter()
            .find_map(|item| {
                let Item::Class(found) = item else {
                    return None;
                };
                (found.name == class).then_some(found.fields.as_slice())
            })
            .unwrap_or_default()
    }

    /// Whether comparing two values of type `ty` may compare instances of a
    /// class in `asked`: they are some, or hold some.
    fn compares_one_of(
        &self,
        ty: TypeId,
        asked: &HashSet<Symbol>,
        seen: &mut HashSet<TypeId>,
    ) -> bool {
        if !seen.insert(ty) {
            return false;
        }
        let Some(kind) = self.krate.types.get(ty) else {
            return false;
        };
        if matches!(kind, Type::PyValue) {
            return true;
        }
        if let Type::Class { name, .. } = kind {
            if asked.contains(name) {
                return true;
            }
            if self
                .fields_of(*name)
                .iter()
                .any(|field| self.compares_one_of(field.ty, asked, seen))
            {
                return true;
            }
        }
        kind.children()
            .any(|child| self.compares_one_of(child, asked, seen))
    }
}

/// Whether `protocol` answers `==` or `hash()`.
const fn is_equality(protocol: &ClassProtocol) -> bool {
    matches!(
        protocol,
        ClassProtocol::Eq { .. } | ClassProtocol::Hash { .. }
    )
}

/// Whether `value` compares two values, or looks one up among others.
const fn compares_values(value: &Rvalue) -> bool {
    if let Rvalue::Binary { op, .. } = value {
        op.is_equality()
    } else {
        hashes_values(value)
            || matches!(
                value,
                Rvalue::ListContains { .. }
                    | Rvalue::ListCount { .. }
                    | Rvalue::ListIndex { .. }
                    | Rvalue::ListRemove { .. }
                    | Rvalue::ListSearch { .. }
                    | Rvalue::TupleContains { .. }
            )
    }
}

/// Whether `value` hashes a value to find or place it in a set or a dict.
const fn hashes_values(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::SetContains { .. }
            | Rvalue::SetAdd { .. }
            | Rvalue::SetRemove { .. }
            | Rvalue::SetUpdate { .. }
            | Rvalue::SetBinary { .. }
            | Rvalue::SetRelation { .. }
            | Rvalue::SetDisjoint { .. }
            | Rvalue::ListToSet { .. }
            | Rvalue::Set(_)
            | Rvalue::DictContainsKey { .. }
            | Rvalue::DictGet { .. }
            | Rvalue::DictSet { .. }
            | Rvalue::DictSetDefault { .. }
            | Rvalue::DictPop { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictUpdate { .. }
            | Rvalue::ListPairsToDict { .. }
            | Rvalue::Dict(_)
            | Rvalue::PythonDictRead { .. }
            | Rvalue::PyNumericCall {
                op: PyNumericOp::HashValue,
                ..
            }
    )
}
