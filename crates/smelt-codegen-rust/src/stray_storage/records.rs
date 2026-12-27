//! A property that holds a record, given one of another type through a view.
//!
//! ```ts
//! interface Link { id: number; next?: Link }
//! class Cell { next?: Cell; constructor(public id: number) {} }
//! const a = new Cell(1);
//! const view: Link = a;
//! const plain: Link = { id: 2 };
//! view.next = plain;   // no `Cell`
//! ```
//!
//! The field is a `Cell`, and `plain` is not one. It is kept beside `a`, as any value
//! a field cannot hold is, and every view and every whole-object read of `a` answers
//! `plain` itself.
//!
//! A read at the record's own type, `a.next`, answers a `Cell` with the values of
//! `plain` at that moment, made for that read, that *stands in* for it: it has
//! `plain`'s identity, so `a.next === plain`. A property a `Cell` requires and `plain`
//! lacks throws, as it does for any object converted to a `Cell`.
//!
//! What it does not do is pass a write on: `a.next.id = 5` changes the stand-in. The
//! handle's type says that its cell is a `Cell`'s, and `plain`'s is not.

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

use super::{Crossing, ERASED, Side, StrayPlan, absent_text, hierarchy, key_text};
use crate::EmitError;
use crate::emitter::EmitContext;
use crate::structural_views::{self, StructuralViews};

/// The record a present value of a type is: the type, its name and its Rust type.
pub(super) struct Held<'text> {
    /// The record's type, without its absences.
    ty: TypeId,
    /// Its name.
    name: Symbol,
    /// It as Rust.
    pub(super) text: &'text str,
    /// The `Rc` of the object `smelt_record`.
    cell: String,
}

impl<'text> Held<'text> {
    /// The record the type `ty`, `text` as Rust, holds; `None` when it holds something
    /// else, or a record that is copied and has no identity.
    pub(super) fn of(
        mir: &Mir,
        context: &EmitContext,
        (ty, text): (TypeId, &'text str),
    ) -> Option<Self> {
        match mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => {
                let payload = text.strip_prefix("Option<")?.strip_suffix('>')?;
                Self::of(mir, context, (*inner, payload))
            }
            Some(Type::Class { name, .. }) if context.is_reference_class(*name) => {
                let callable = mir.interfaces.iter().any(|interface| {
                    interface.name == *name && crate::classify::is_callable_shape(mir, interface)
                });
                (!callable).then_some(Self {
                    ty,
                    name: *name,
                    text,
                    cell: if context.structural_views().is_closed(*name) {
                        "smelt_record.0.clone().smelt_any()".to_owned()
                    } else {
                        "::std::rc::Rc::clone(&smelt_record.0)".to_owned()
                    },
                })
            }
            _ => None,
        }
    }

    /// `value`, a kept object, as this record: itself when it is one, else a stand-in.
    pub(super) fn taken(&self, value: &str) -> String {
        format!(
            "smelt_stand_in({value}, |smelt_record: &{}| {})",
            self.text, self.cell
        )
    }

    /// The Rust types whose handles are this record: its own, and those of the records
    /// seen as it in place.
    fn handles(&self, mir: &Mir, context: &EmitContext) -> Result<Vec<String>, EmitError> {
        let further = if context.structural_views().is_target(self.name) {
            structural_views::implementor_origins(mir, context, self.name)?
        } else if let Some(class) = crate::classes::find_class(mir, self.name)
            && let Some(Type::Class { args, .. }) = mir.types.get(self.ty)
            && context.is_polymorphic_class(self.name)
        {
            let texts = args
                .iter()
                .map(|arg| structural_views::scoped_type_text(mir, context, *arg, &HashSet::new()))
                .collect::<Result<Vec<_>, _>>()?;
            let same = |index: usize, ty: TypeId| Some(args.get(index) == Some(&ty));
            crate::class_polymorphism::subclass_origins_at(mir, context, class, &texts, &same)?
        } else {
            Vec::new()
        };
        Ok(std::iter::once(self.text.to_owned())
            .chain(further.into_iter().map(|origin| origin.handle))
            .collect())
    }
}

/// A test that the erased value a store method was given is one its field, of the type
/// `held`, takes as it is: an absence of the type, or an instance of its record. `None`
/// when the field holds no record.
pub(crate) fn instance_test(
    mir: &Mir,
    context: &EmitContext,
    held: (TypeId, &str),
) -> Result<Option<String>, EmitError> {
    let Some(record) = Held::of(mir, context, held) else {
        return Ok(None);
    };
    let mut tests = Vec::new();
    let mut ty = held.0;
    while let Some(Type::Optional(inner, absence)) = mir.types.get(ty) {
        tests.push(format!("matches!({ERASED}, {})", absent_text(*absence)));
        ty = *inner;
    }
    let instance = record
        .handles(mir, context)?
        .into_iter()
        .map(|handle| format!("smelt_object.smelt_origin::<{handle}>().is_some()"))
        .collect::<Vec<_>>()
        .join(" || ");
    tests.push(format!(
        "matches!(&{ERASED}, SmeltUnknown::Object(smelt_object) if {instance})"
    ));
    Ok(Some(format!("({})", tests.join(" || "))))
}

/// The record a property is read of at its own type.
pub(crate) struct Owner<'text> {
    /// Its cell, an `Rc`.
    pub(crate) cell: &'text str,
    /// Its Rust type.
    pub(crate) handle: &'text str,
    /// Its field for the property, given the text of the cell.
    pub(crate) place: &'text dyn Fn(&str) -> String,
    /// Whether that stores the property's presence.
    pub(crate) keyed: bool,
}

/// The cell to borrow to read the property `field`, `text` as Rust, of `owner`: its
/// own, or one that holds a stand-in for the object kept in the property's place.
/// `None` when the property holds no record.
pub(crate) fn typed_read(
    mir: &Mir,
    context: &EmitContext,
    owner: &Owner<'_>,
    (field, text): (&MirField, &str),
) -> Result<Option<String>, EmitError> {
    if Held::of(mir, context, (field.ty, text)).is_none() {
        return Ok(None);
    }
    let crossing = Crossing {
        mir,
        context,
        scope: &structural_views::params_of(mir, field.ty),
    };
    let taken = crossing.taken((field.ty, text), "smelt_present")?;
    let value = super::presented(taken, owner.keyed);
    Ok(Some(format!(
        "smelt_typed_record(&{}, {}, {}, |smelt_present| {{ let smelt_fresh = <{}>::default(); {} = {value}; ::std::rc::Rc::clone(&smelt_fresh.0) }})",
        owner.cell,
        key_text(mir, field.name),
        !super::may_be_missing(mir, field.ty),
        owner.handle,
        (owner.place)("smelt_fresh.0"),
    )))
}

impl StrayPlan {
    /// Find the records one of these properties holds, and every type an object of
    /// theirs is seen as.
    pub(super) fn find_records(&mut self, mir: &Mir, views: &StructuralViews) {
        // A class value takes records too: for a property it keeps, and for a static.
        let mut types: Vec<TypeId> = self
            .sides
            .values()
            .map(|side| match side {
                Side::Kept(ty) | Side::Refused(ty) => *ty,
            })
            .collect();
        for (owner, name) in &self.stored {
            let declared = |record: Symbol| {
                structural_views::view_source_fields(mir, record)
                    .into_iter()
                    .flatten()
                    .find(|field| field.name.0 == *name)
                    .map(|field| field.ty)
            };
            // One it does not declare has the types of the views that do.
            if let Some(own) = declared(Symbol(*owner)) {
                types.push(own);
            } else {
                let seen = views.targets(Symbol(*owner)).iter();
                types.extend(seen.filter_map(|target| declared(*target)));
            }
        }
        let mut found = BTreeSet::new();
        for ty in types {
            let held = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
            let Some(Type::Class { name: record, .. }) = mir.types.get(held) else {
                continue;
            };
            for kin in hierarchy(mir, *record).into_iter().chain([*record]) {
                found.insert(kin.0);
                found.extend(views.targets(kin).iter().map(|target| target.0));
            }
        }
        self.records = found;
    }

    /// Whether an object of the record `name` may be a stand-in, or the one a stand-in
    /// is compared with.
    pub(crate) fn stands_in(&self, name: Symbol) -> bool {
        self.records.contains(&name.0)
    }

    /// Whether an object of any record may.
    pub(crate) fn any_stands_in(&self) -> bool {
        !self.records.is_empty()
    }

    /// Whether the property `field` of an object seen as `target` may be read as a
    /// stand-in by the accessors of `target`.
    pub(crate) fn stands_in_at(
        &self,
        views: &StructuralViews,
        target: Symbol,
        field: Symbol,
    ) -> bool {
        self.any_stands_in()
            && std::iter::once(&target)
                .chain(views.implementors(target))
                .any(|own| self.stores(*own, field))
    }
}
