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
//! An interface over `number` keys alone also admits an array
//! (`ClassRegistry::is_array_like`), which a dictionary is not.

use oxc::ast::ast::{TSIndexSignature, TSInterfaceDeclaration, TSInterfaceHeritage, TSSignature};
use smelt_hir::{Item, Symbol, Type, TypeId};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::resolve::TypeBinding;

impl ModuleBuilder<'_> {
    /// The dictionary `interface` declares, its type parameters in scope; `None`
    /// for one with a member that has a name, or with a parent that is no
    /// dictionary.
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
    fn heritage_dictionary(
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
    fn index_signatures_dictionary(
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
