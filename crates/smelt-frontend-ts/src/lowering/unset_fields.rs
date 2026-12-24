//! Tests of a value that can be a class field nothing has set yet.
//!
//! A class instance is always truthy, so a test of a value of class type is a
//! constant. But `this.q` is `undefined` until something sets it, whatever its
//! declared type:
//!
//! ```ts
//! class Q { constructor(public h: H) { h.look(); } }
//! class H { q: Q; constructor() { this.q = new Q(this); } look() { if (this.q) .. } }
//! ```
//!
//! Lowering to MIR stores such a field as an option where the default value of the
//! class would otherwise have no end (`smelt-mir`'s `lower::passes::unset_fields`),
//! which only a class that leads back to itself along its required fields has. So a
//! binding or a field of such a class is tested as `Q | undefined`: a value that is
//! never missing answers the same, and one that is, answers as in Node.

use std::collections::HashSet;

use smelt_hir::{Body, ExprKind, Symbol, Type, TypeId};

use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena as _;

impl ModuleBuilder<'_> {
    /// Types `read`, a binding or a field about to be tested, as optional when it
    /// can hold an unset field; whether it did.
    pub(in crate::lowering) fn unset_read_as_optional(
        &mut self,
        read: smelt_hir::ExprId,
        body: &mut Body,
    ) -> bool {
        let Some(expr) = body.expr_at_mut(read) else {
            return false;
        };
        if !matches!(expr.kind, ExprKind::Local(_) | ExprKind::Field { .. }) {
            return false;
        }
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(expr.ty) else {
            return false;
        };
        if !self.leads_back_to_itself(*name) {
            return false;
        }
        let optional = Type::Optional(expr.ty, smelt_hir::Absence::Undefined);
        expr.ty = self.ctx.krate.types.intern(optional);
        true
    }

    /// Whether the required fields of the class or interface `record` lead to a
    /// value of `record` again.
    fn leads_back_to_itself(&self, record: Symbol) -> bool {
        let mut seen = HashSet::new();
        let mut open = self.required_records(record);
        while let Some(next) = open.pop() {
            if next == record {
                return true;
            }
            if seen.insert(next) {
                open.extend(self.required_records(next));
            }
        }
        false
    }

    /// The records a value of the class or interface `record` cannot be without:
    /// those its own fields name, and its bases, whose fields it has too. A class
    /// being lowered is known by the fields recorded so far.
    fn required_records(&self, record: Symbol) -> Vec<Symbol> {
        let class = self.find_class(record);
        let mut found: Vec<Symbol> = class
            .into_iter()
            .flat_map(|declared| {
                declared
                    .base
                    .into_iter()
                    .chain(declared.extra_bases.clone())
            })
            .collect();
        let text = self.ctx.krate.symbols.get(record);
        let fields = class
            .map(|declared| &declared.fields)
            .or_else(|| self.find_interface(record).map(|declared| &declared.fields))
            .or_else(|| text.and_then(|name| self.classes.fields(name)))
            .or_else(|| self.types.alias_fields(record));
        for field in fields.into_iter().flatten().filter(|field| !field.optional) {
            self.collect_required(field.ty, &mut found);
        }
        found
    }

    /// Adds the records a value of type `ty` is made of.
    fn collect_required(&self, ty: TypeId, found: &mut Vec<Symbol>) {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, args }) => {
                found.push(*name);
                for arg in args {
                    self.collect_required(*arg, found);
                }
            }
            Some(Type::Tuple(items) | Type::Union(items)) => {
                for item in items {
                    self.collect_required(*item, found);
                }
            }
            Some(Type::Future(item) | Type::Mapped(item)) => self.collect_required(*item, found),
            _ => {}
        }
    }
}
