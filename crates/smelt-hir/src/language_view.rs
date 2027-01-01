//! The view one source language has of a type from the other.
//!
//! A mixed crate stores text two ways: a JavaScript string is UTF-16
//! ([`Type::String`]) and a Python `str` is UTF-8 ([`Type::PyStr`]). A value
//! that crosses between the languages (an argument passed to a function the
//! other language defines, a result, a field or a constant read from it) has
//! one type on each side. [`view_in`] answers what that type is in a given
//! language, and [`crosses_into`] whether a type carries the other language's
//! text, which is exactly when a crossing needs a conversion. A frontend marks
//! each crossing with an `ExprKind::TypeAssert` to the view, and the Rust
//! backend's coercion converts the representation, element by element through
//! containers.
//!
//! Integers cross one way too: a Python `int` ([`Type::PyInt`], unbounded) is
//! a TypeScript `number` ([`Type::Float`]) on the TypeScript side.
//!
//! Neither frontend produces the other language's text type itself, so the
//! presence of [`Type::String`] in a Python expression's type (or
//! [`Type::PyStr`] in a TypeScript one) is the crossing: no module bookkeeping
//! is needed to find it, and no crossing can be missed by a rule that forgot
//! to ask.

use crate::{Rewrite, Type, TypeId, TypeInterner, rewritten};

/// A source language of a mixed crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLanguage {
    /// TypeScript, whose text is [`Type::String`].
    TypeScript,
    /// Python, whose text is [`Type::PyStr`].
    Python,
}

impl SourceLanguage {
    /// Each type of the other language this language has its own spelling
    /// for, paired with that spelling.
    ///
    /// Text crosses both ways. A Python `int` ([`Type::PyInt`], unbounded)
    /// is a `number` once TypeScript holds it, as it is when Node reads a
    /// Python integer; a TypeScript `number` is already a Python `float`, so
    /// nothing maps the other way. A Python `Any` ([`Type::PyValue`]) is an
    /// `unknown` there.
    const fn foreign_types(self) -> &'static [(Type, Type)] {
        match self {
            Self::TypeScript => &[
                (Type::PyStr, Type::String),
                (Type::PyInt, Type::Float),
                (Type::PyValue, Type::Unknown),
            ],
            Self::Python => &[(Type::String, Type::PyStr)],
        }
    }

    /// This language's spelling of `found`, when it is a type of the other
    /// language.
    fn own_spelling(self, found: &Type) -> Option<Type> {
        self.foreign_types()
            .iter()
            .find(|(foreign, _)| foreign == found)
            .map(|(_, own)| own.clone())
    }
}

/// Whether `ty` carries a type of the other language anywhere, seen from
/// `language`.
#[must_use]
pub fn crosses_into(types: &TypeInterner, ty: TypeId, language: SourceLanguage) -> bool {
    types.holds(ty, |found| language.own_spelling(found).is_some())
}

/// `ty` as `language` sees it: every type of the other language replaced by
/// `language`'s own spelling of it, through every container, union and
/// signature.
pub fn view_in(types: &mut TypeInterner, ty: TypeId, language: SourceLanguage) -> TypeId {
    if !crosses_into(types, ty, language) {
        return ty;
    }
    let view = rewritten(types, ty, |types, _, found| {
        Rewrite::to_or_parts(language.own_spelling(found).map(|own| types.intern(own)))
    });
    view.unwrap_or(ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Python view replaces JavaScript text through containers, and leaves
    /// a type with no foreign text as it is.
    #[test]
    fn views_replace_the_other_languages_text() {
        let mut types = TypeInterner::default();
        let js = types.intern(Type::String);
        let py = types.intern(Type::PyStr);
        let float = types.intern(Type::Float);
        let list = types.intern(Type::List(js));
        let optional = types.intern(Type::Optional(list, crate::Absence::Undefined));
        let viewed = view_in(&mut types, optional, SourceLanguage::Python);
        let py_list = types.intern(Type::List(py));
        assert_eq!(
            types.get(viewed),
            Some(&Type::Optional(py_list, crate::Absence::Undefined))
        );
        assert!(crosses_into(&types, optional, SourceLanguage::Python));
        assert!(!crosses_into(&types, optional, SourceLanguage::TypeScript));
        assert_eq!(view_in(&mut types, float, SourceLanguage::Python), float);
        assert_eq!(
            view_in(&mut types, py_list, SourceLanguage::TypeScript),
            list
        );
    }
}
