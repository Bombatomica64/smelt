//! Which types have a value of a type parameter in them.
//!
//! `fn(T) -> T` names a parameter and holds none of its values: it takes one and
//! gives one when it is called. So does a record all of whose fields are such
//! functions, or name no parameter (`{ make?: (value: Date) => T; count: number }`).
//! What `undefined` found past the end of a list can be in is what holds a value
//! ([`crate::missing_flow`]).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the walk of missing values asks this"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Step, Symbol, Type, TypeId};
use smelt_mir::Mir;

use crate::generic_bindings::{collect_type_param_occurrences, visit_type_params};

/// What a missing value is one of: a type parameter, or nothing the types say, as
/// in an erased place.
pub(crate) type Kind = Option<Symbol>;

/// Whether a value of type `ty` can be, or have in it, a function: one of its type
/// says so, or it is a record or an erased value, as one of a type parameter that a
/// function type lists as its own is.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
pub(crate) fn may_hold_function(mir: &Mir, ty: TypeId) -> bool {
    mir.types.holds(ty, |kind| match kind {
        Type::Function(_) | Type::Class { .. } | Type::Unknown | Type::Mapped(_) => true,
        Type::TypeParam { name } => name.is_own_param(),
        _ => false,
    })
}

/// What the values of each type of a program are of.
pub(crate) struct StoredKinds<'mir> {
    /// The program.
    pub(crate) mir: &'mir Mir,
    /// What the fields of each record store, as the record declares its parameters.
    /// One that has more than its declared fields is not here.
    own: HashMap<Symbol, HashSet<Kind>>,
    /// What was asked of each type before.
    known: elsa::FrozenMap<TypeId, Box<Contents>>,
}

/// What a value of one type can have in it.
struct Contents {
    /// See [`StoredKinds::of_type`].
    stored: HashSet<Kind>,
    /// Whether the type names a type parameter.
    names_param: bool,
    /// See [`may_hold_function`].
    holds_function: bool,
}

impl<'mir> StoredKinds<'mir> {
    /// Read every record, to a fixpoint. It ends with whatever arguments a record
    /// gives itself (`next: Nest<T[]>`), as only names of parameters are added, and
    /// the program has finitely many.
    pub(crate) fn of(mir: &'mir Mir) -> Self {
        // The fields of a class another one extends are not all an object of it has.
        let extended: HashSet<Symbol> = mir
            .classes
            .iter()
            .flat_map(|class| class.base.iter().chain(&class.extra_bases))
            .copied()
            .collect();
        let names = mir.classes.iter().map(|class| class.name);
        let records: Vec<(Symbol, Vec<TypeId>)> = names
            .chain(mir.interfaces.iter().map(|interface| interface.name))
            .filter(|name| !extended.contains(name))
            .map(|name| {
                let fields = crate::classify::record_fields(mir, name);
                (name, fields.iter().map(|field| field.ty).collect())
            })
            .collect();
        let own = records.iter().map(|(name, _)| (*name, HashSet::new()));
        let mut kinds = Self {
            mir,
            own: own.collect(),
            known: elsa::FrozenMap::new(),
        };
        let mut grows = true;
        while grows {
            grows = false;
            for (name, fields) in &records {
                let found: HashSet<Kind> = fields.iter().flat_map(|ty| kinds.read(*ty)).collect();
                let stored = kinds.own.entry(*name).or_default();
                let known = stored.len();
                stored.extend(found);
                grows |= stored.len() > known;
            }
        }
        kinds
    }

    /// The type parameters a value of type `ty` is of, or has values of in it, and
    /// `None` where it can have an erased one.
    pub(crate) fn of_type(&self, ty: TypeId) -> &HashSet<Kind> {
        &self.contents(ty).stored
    }

    /// Whether a value of type `ty` can be, or have in it, a function.
    pub(crate) fn may_hold_function(&self, ty: TypeId) -> bool {
        self.contents(ty).holds_function
    }

    /// Whether a missing value, or a function called with one, can be in a value of
    /// type `ty`.
    pub(crate) fn is_followed(&self, ty: TypeId) -> bool {
        let contents = self.contents(ty);
        contents.names_param || contents.holds_function
    }

    /// What a value of type `ty` can have in it, read once for each type.
    fn contents(&self, ty: TypeId) -> &Contents {
        self.known.get(&ty).unwrap_or_else(|| {
            let contents = Contents {
                stored: self.read(ty),
                names_param: visit_type_params(self.mir, ty, &mut |_| true),
                holds_function: may_hold_function(self.mir, ty),
            };
            self.known.insert(ty, Box::new(contents))
        })
    }

    /// [`Self::of_type`], while the records are still being read.
    fn read(&self, ty: TypeId) -> HashSet<Kind> {
        let mut stored = HashSet::new();
        self.add(ty, &mut stored);
        stored
    }

    /// Add what a value of type `ty` stores.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn add(&self, ty: TypeId, stored: &mut HashSet<Kind>) {
        self.mir.types.search(ty, |_, kind| match kind {
            Type::TypeParam { name } => {
                stored.insert(Some(*name).filter(|param| !param.is_own_param()));
                Step::Past
            }
            Type::Unknown => {
                stored.insert(None);
                Step::Past
            }
            Type::Function(_) => Step::Past,
            Type::Class { name, args } => {
                self.add_record(*name, args, stored);
                Step::Past
            }
            _ => Step::Into,
        });
    }

    /// [`Self::add`] for the record `name` at the type arguments `args`.
    fn add_record(&self, name: Symbol, args: &[TypeId], stored: &mut HashSet<Kind>) {
        let Some(own) = self.own.get(&name) else {
            let mut named = HashSet::new();
            for arg in args {
                collect_type_param_occurrences(self.mir, *arg, &mut named);
            }
            stored.extend(named.into_iter().map(Some));
            stored.insert(None);
            return;
        };
        if own.is_empty() {
            return;
        }
        let declared = crate::structural_views::record_type_params(self.mir, name);
        for param in own {
            let given = declared
                .iter()
                .position(|candidate| Some(*candidate) == *param)
                .and_then(|at| args.get(at));
            // Without one it is erased, a default the record's name leaves out, or a
            // parameter of the function a class is declared in.
            match given {
                Some(arg) => self.add(*arg, stored),
                None => {
                    stored.insert(*param);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use smelt_hir::{
        Absence, FileId, OriginalNameTable, Span, SymbolInterner, TypeInterner, TypeParamDef,
        Visibility,
    };
    use smelt_mir::{MirField, MirInterface};

    use super::*;

    const T: Symbol = Symbol(0);
    const U: Symbol = Symbol(1);

    /// The record `name<T>` with fields of the types `fields`.
    fn record(name: Symbol, fields: &[TypeId]) -> MirInterface {
        let span = Span::new(FileId(0), 0, 0);
        let field = |(at, ty): (u32, &TypeId)| MirField {
            name: Symbol(at),
            ty: *ty,
            visibility: Visibility::Public,
            optional: false,
            span,
        };
        MirInterface {
            name,
            type_params: vec![TypeParamDef {
                name: T,
                constraint: None,
                default: None,
                span,
                implicit_param: None,
                callable_view: None,
            }],
            extends: Vec::new(),
            fields: (0..).zip(fields).map(field).collect(),
            methods: Vec::new(),
            decode_facts: Vec::new(),
        }
    }

    /// What `asked` stores in a program with `records`.
    fn stored(types: TypeInterner, records: Vec<MirInterface>, asked: TypeId) -> HashSet<Kind> {
        let mut mir = Mir::new(
            types,
            SymbolInterner::default(),
            OriginalNameTable::default(),
        );
        mir.interfaces = records;
        StoredKinds::of(&mir).of_type(asked).clone()
    }

    /// `Nest<T> = { value: T; next?: Nest<T[]> }` has no last type argument, and stores
    /// values of `T` alone, and so does a record read before it that has one.
    #[test]
    fn a_record_whose_arguments_grow_stores_its_parameter() {
        let nest = Symbol(10);
        let mut types = TypeInterner::default();
        let own = types.intern(Type::TypeParam { name: T });
        let list = types.intern(Type::List(own));
        let class = |arg| Type::Class {
            name: nest,
            args: vec![arg],
        };
        let deeper = types.intern(class(list));
        let optional = types.intern(Type::Optional(deeper, Absence::Undefined));
        let other = types.intern(Type::TypeParam { name: U });
        let inner = types.intern(class(own));
        let outer = Symbol(9);
        let asked = types.intern(Type::Class {
            name: outer,
            args: vec![other],
        });

        assert_eq!(
            stored(
                types,
                vec![record(outer, &[inner]), record(nest, &[own, optional])],
                asked
            ),
            HashSet::from([Some(U)])
        );
    }

    /// Thirty records that each have all the others in them are read once each, not
    /// once for every way from one to another.
    #[test]
    fn records_that_hold_each_other_are_read_once() {
        let mut types = TypeInterner::default();
        let own = types.intern(Type::TypeParam { name: T });
        let names: Vec<Symbol> = (10..40).map(Symbol).collect();
        let mut record_of = |name: &Symbol| {
            types.intern(Type::Class {
                name: *name,
                args: vec![own],
            })
        };
        let asked = record_of(&Symbol(10));
        let mut fields: Vec<TypeId> = names.iter().map(record_of).collect();
        fields.push(own);
        let records = names.iter().map(|name| record(*name, &fields)).collect();

        assert_eq!(stored(types, records, asked), HashSet::from([Some(T)]));
    }
}
