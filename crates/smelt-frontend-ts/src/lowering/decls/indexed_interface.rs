//! An interface that only says what its keys hold is a dictionary.
//!
//! ```ts
//! interface Ages { [name: string]: number }
//! interface Kept extends Ages {}
//! ```
//!
//! declare what `Record<string, number>` names, so they are declared as an alias
//! of it, as `type Ages = { [name: string]: number }` is. A struct with no fields
//! would hold none of the keys: a member of it is no field, and a write to a key
//! only the running program knows finds nothing to write to.
//!
//! An interface without a member or a parent is another name of `{}`, the type of
//! every value but `null` and `undefined`.
//!
//! An interface over `number` keys alone also admits an array
//! (`ClassRegistry::is_array_like`), which a dictionary is not.

use oxc::ast::ast::{TSIndexSignature, TSInterfaceDeclaration, TSInterfaceHeritage, TSSignature};
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::{Body, ErasureReason, Expr, ExprId, ExprKind, Item, Literal, Symbol, Type, TypeId};
use std::collections::{HashMap, HashSet};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::resolve::TypeBinding;

impl ModuleBuilder<'_> {
    /// The dictionary `interface` declares, its type parameters in scope, or `{}`
    /// for one that asks for no member; `None` for one with a member that has a
    /// name, or with a parent that is no dictionary.
    pub(in crate::lowering) fn interface_dictionary(
        &mut self,
        name: Symbol,
        interface: &TSInterfaceDeclaration<'_>,
    ) -> Option<Result<TypeId, SmeltError>> {
        if self.ctx.interface_additions.contains_key(&name)
            || self.classes.is_array_like(name)
            || !interface
                .body
                .body
                .iter()
                .all(|member| matches!(member, TSSignature::TSIndexSignature(_)))
        {
            return None;
        }
        // It asks for nothing. Another declaration of the name, an interface with
        // members or a class, is found before this alias.
        if interface.body.body.is_empty() && interface.extends.is_empty() {
            return Some(Ok(self.erase(ErasureReason::OpenLayout)));
        }
        let mut parents = Vec::new();
        for heritage in &interface.extends {
            match self.heritage_dictionary(heritage)? {
                Ok(parent) => parents.push(parent),
                Err(error) => return Some(Err(error)),
            }
        }
        // What the interface says itself is at least as narrow as its parents.
        if interface.body.body.is_empty() {
            let (first, rest) = parents.split_first()?;
            return rest
                .iter()
                .all(|parent| parent == first)
                .then_some(Ok(*first));
        }
        Some(self.index_signatures_dictionary(&interface.body.body))
    }

    /// The dictionary the parent `heritage` of an interface is, if it is one.
    pub(super) fn heritage_dictionary(
        &mut self,
        heritage: &TSInterfaceHeritage<'_>,
    ) -> Option<Result<TypeId, SmeltError>> {
        let written = heritage.type_name.get_identifier_reference()?.name.as_str();
        if written == "Record" && self.resolve_type_name(written) == TypeBinding::Lib {
            let [key, value] = heritage.type_arguments.as_ref()?.params.as_slice() else {
                return None;
            };
            return Some(self.record_type(key, value, heritage.span));
        }
        let (name, args) = match self.interface_heritage(heritage) {
            Ok(parent) => parent,
            Err(error) => return Some(Err(error)),
        };
        if self.find_interface(name).is_some() && !self.alias_shadows_interface(name, written) {
            return None;
        }
        let alias = self.visible_type_alias(name, written)?.clone();
        let place = self.span(heritage.span.start, heritage.span.end);
        let substitutions = match self.type_argument_substitution(&alias.type_params, &args, place)
        {
            Ok(substitutions) => substitutions,
            Err(error) => return Some(Err(error)),
        };
        let ty = self.substitute_type_params(alias.ty, &substitutions);
        matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(..))).then_some(Ok(ty))
    }

    /// The dictionary of the index signatures among `members`. The values of a
    /// `number` signature are values of the `string` one beside it too.
    pub(super) fn index_signatures_dictionary(
        &mut self,
        members: &[TSSignature<'_>],
    ) -> Result<TypeId, SmeltError> {
        let mut values = Vec::new();
        let mut key = Type::String;
        for member in members {
            if let TSSignature::TSIndexSignature(index) = member {
                values.push(self.ts_type_to_hir(&index.type_annotation.type_annotation)?);
                if self.is_symbol_index(index) {
                    key = Type::PropKey;
                }
            }
        }
        let key_ty = self.ctx.krate.types.intern(key);
        Ok(self.dictionary_of(key_ty, values))
    }

    /// The dictionary that holds what an object of type `ty` has beside the
    /// properties its class or interface names, `None` for one without an index
    /// signature.
    pub(in crate::lowering) fn open_dictionary(&mut self, ty: TypeId) -> Option<TypeId> {
        let mut known = ty;
        let mut seen = HashSet::new();
        while let Some(Type::Class { name, args }) = self.ctx.krate.types.get(known).cloned() {
            if !seen.insert(name) {
                return None;
            }
            let place = self.span(0, 0);
            if let Some(interface) = self.find_interface(name) {
                let index = interface.index?;
                let params = interface.type_params.clone();
                let substitutions = self
                    .type_argument_substitution(&params, &args, place)
                    .ok()?;
                return Some(self.substitute_type_params(index, &substitutions));
            }
            let class = self.class_by_symbol(name).cloned();
            let params = class
                .as_ref()
                .map(|class| class.type_params.clone())
                .or_else(|| self.ctx.class_type_params.get(&name).cloned())
                .unwrap_or_default();
            let substitutions = if args.is_empty() {
                HashMap::new()
            } else {
                self.type_argument_substitution(&params, &args, place)
                    .ok()?
            };
            if let Some(value) = self.classes.index_value(name) {
                let value_ty = self.substitute_type_params(value, &substitutions);
                let key_ty = self.ctx.krate.types.intern(Type::String);
                return Some(self.ctx.krate.types.intern(Type::Dict(key_ty, value_ty)));
            }
            let (base, base_args) = class
                .and_then(|class| class.base.map(|base| (base, class.base_args)))
                .or_else(|| self.classes.base_of_symbol(name).cloned())
                .or_else(|| self.types.class_base_ahead(name).cloned())?;
            let inherited = base_args
                .into_iter()
                .map(|arg| self.substitute_type_params(arg, &substitutions))
                .collect();
            known = self.ctx.krate.types.intern(Type::Class {
                name: base,
                args: inherited,
            });
        }
        None
    }

    /// The dictionary a literal of the record type `ty` is written as, one that
    /// holds the named properties too, `None` for one without an index signature.
    pub(in crate::lowering) fn whole_dictionary(&mut self, ty: TypeId) -> Option<TypeId> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        self.find_interface(name)?;
        let open = self.open_dictionary(ty)?;
        let Some(&Type::Dict(key, value)) = self.ctx.krate.types.get(open) else {
            return None;
        };
        let named = self.contextual_record_literal_fields(ty)?;
        let mut held = vec![value];
        for field in named {
            held.push(self.class_field_type(ty, field.name).ok()?);
        }
        Some(self.dictionary_of(key, held))
    }

    /// The dictionary a literal with `entries` at the record type `slot` is
    /// written as, `None` when it is the record itself: every key is a name of
    /// it, in the order it declares them.
    ///
    /// The other keys of the literal, and the order of all of them, are the
    /// object's, which the record takes over from the dictionary it is built
    /// from.
    pub(in crate::lowering) fn open_literal_type(
        &mut self,
        slot: TypeId,
        entries: &[(ExprId, ExprId)],
        body: &Body,
    ) -> Option<TypeId> {
        let record = self.optional_receiver_inner_type(slot);
        let whole = self.whole_dictionary(record)?;
        let named = self.contextual_record_literal_fields(record)?;
        let mut last = None;
        for (key, _) in entries {
            let place = match body.expr_at(*key).map(|key| &key.kind) {
                Some(ExprKind::Literal(Literal::String(text))) => named.iter().position(|field| {
                    self.ctx.krate.symbols.source(field.name) == Some(text.as_str())
                }),
                _ => None,
            };
            if place.is_none() || place < last {
                return Some(whole);
            }
            last = place;
        }
        None
    }

    /// The type of a property of `ty` that only its index signature describes.
    pub(in crate::lowering) fn open_value_type(&mut self, ty: TypeId) -> Option<TypeId> {
        if let Some(dictionary) = self.open_dictionary(ty)
            && let Some(Type::Dict(_, value)) = self.ctx.krate.types.get(dictionary)
        {
            return Some(*value);
        }
        // Over `number` keys alone, on what an array may be.
        match self.ctx.krate.types.get(ty) {
            Some(Type::Class { name, .. }) => self.interfaces.index_value(*name),
            _ => None,
        }
    }

    /// `receiver` as what the property `named` of it is read, written or deleted
    /// on: the object seen as a dictionary when only an index signature describes
    /// the property, and for a key the program computes (`None`), which may name
    /// any of them. The dictionary is a view, so the object stays the one place
    /// that says where a key lives.
    pub(in crate::lowering) fn keyed_receiver(
        &mut self,
        receiver: ExprId,
        named: Option<Symbol>,
        body: &mut Body,
    ) -> Result<ExprId, SmeltError> {
        let ty = Self::expr_ty(body, receiver);
        let held = self.optional_receiver_inner_type(ty);
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(held).cloned() else {
            return Ok(receiver);
        };
        let Some(dictionary) = self.open_dictionary(held) else {
            return Ok(receiver);
        };
        if let Some(field) = named
            && self
                .declared_class_member_type(held, name, &args, field)?
                .is_some()
        {
            return Ok(receiver);
        }
        let (_, undefined, null) = peel_optional(&self.ctx.krate.types, ty);
        let seen = rebuild_optional(&mut self.ctx.krate.types, dictionary, undefined, null);
        let span = body
            .expr_at(receiver)
            .map_or_else(|| self.span(0, 0), |expr| expr.span);
        Ok(body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: receiver },
            ty: seen,
            span,
        }))
    }

    /// Whether the keys of the signature `index` can be symbols.
    pub(in crate::lowering) fn is_symbol_index(&self, index: &TSIndexSignature<'_>) -> bool {
        self.record_key_surface_holds_symbols(&index.parameter.type_annotation.type_annotation)
    }

    /// Declare the interface `name` as another name of the dictionary `ty`.
    pub(super) fn push_dictionary_interface(
        &mut self,
        (name, name_text): (Symbol, String),
        type_params: Vec<smelt_hir::TypeParamDef>,
        ty: TypeId,
        span: smelt_hir::Span,
    ) -> smelt_hir::ItemId {
        let item = self
            .ctx
            .krate
            .push_item(Item::TypeAlias(smelt_hir::TypeAlias {
                name,
                type_params,
                ty,
                span,
                decode_facts: None,
            }));
        self.items.insert(name_text, item);
        item
    }
}
