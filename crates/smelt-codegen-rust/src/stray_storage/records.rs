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
//! lacks throws, as it does for any object converted to a `Cell`. A call of a method of
//! `Cell` runs `plain`'s own of that name, and throws when it has none
//! (`emitter::stand_in_method`).
//!
//! A property that holds a union of records takes an instance of any arm, and a read of
//! another object at the union's type answers a stand-in of the arm the object is
//! converted to.
//!
//! What it does not do is pass a write on: `a.next.id = 5` changes the stand-in. The
//! handle's type says that its cell is a `Cell`'s, and `plain`'s is not.

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::stray_properties::mentions_param;
use smelt_mir::{Mir, MirField};

use super::{Crossing, ERASED, Side, StrayPlan, absent_text, hierarchy, key_text};
use crate::EmitError;
use crate::emitter::EmitContext;
use crate::structural_views::{self, StructuralViews};

/// A record a value of some type may be: its type, its name and its Rust type.
struct HeldRecord {
    /// The record's type.
    ty: TypeId,
    /// Its name.
    name: Symbol,
    /// It as Rust.
    text: String,
    /// The `Rc` of the object `smelt_record`.
    cell: String,
}

/// The records a present value of a type may be: the one it names, or those of a
/// union's arms.
pub(super) struct Held<'text> {
    /// The type, without its absences.
    ty: TypeId,
    /// It as Rust.
    pub(super) text: &'text str,
    /// The records.
    records: Shape,
}

/// Where [`Held`] has its records.
enum Shape {
    /// The value is this one.
    Record(HeldRecord),
    /// The value is of this Rust enum, whose arms of these indices are records, and
    /// a test of [`ERASED`] tells the other arms.
    Union {
        /// The enum.
        name: String,
        /// The records, each with its arm.
        records: Vec<(usize, HeldRecord)>,
        /// The tests of the arms that are no record.
        others: Vec<String>,
    },
}

impl HeldRecord {
    /// The record the type `ty`, `text` as Rust, is; `None` when it is something else,
    /// or a record that is copied and has no identity.
    fn of(mir: &Mir, context: &EmitContext, ty: TypeId, text: &str) -> Option<Self> {
        let Some(Type::Class { name, .. }) = mir.types.get(ty) else {
            return None;
        };
        let callable = || {
            mir.interfaces.iter().any(|interface| {
                interface.name == *name && crate::classify::is_callable_shape(mir, interface)
            })
        };
        (context.is_reference_class(*name) && !callable()).then(|| Self {
            ty,
            name: *name,
            text: text.to_owned(),
            cell: if context.structural_views().is_closed(*name) {
                "smelt_record.0.clone().smelt_any()".to_owned()
            } else {
                "::std::rc::Rc::clone(&smelt_record.0)".to_owned()
            },
        })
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
        Ok(std::iter::once(self.text.clone())
            .chain(further.into_iter().map(|origin| origin.handle))
            .collect())
    }

    /// A test that [`ERASED`] is an instance of this record.
    fn instance_test(&self, mir: &Mir, context: &EmitContext) -> Result<String, EmitError> {
        let instance = self
            .handles(mir, context)?
            .into_iter()
            .map(|handle| format!("smelt_object.smelt_origin::<{handle}>().is_some()"))
            .collect::<Vec<_>>()
            .join(" || ");
        Ok(format!(
            "matches!(&{ERASED}, SmeltUnknown::Object(smelt_object) if {instance})"
        ))
    }
}

impl<'text> Held<'text> {
    /// The records the type `ty`, `text` as Rust, holds; `None` when it holds something
    /// else.
    pub(super) fn of(
        mir: &Mir,
        context: &EmitContext,
        (ty, text): (TypeId, &'text str),
    ) -> Result<Option<Self>, EmitError> {
        let records = match mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => {
                let payload = text
                    .strip_prefix("Option<")
                    .and_then(|rest| rest.strip_suffix('>'));
                return payload.map_or(Ok(None), |present| {
                    Self::of(mir, context, (*inner, present))
                });
            }
            Some(Type::Union(_)) => Self::arms(mir, context, ty)?,
            _ => HeldRecord::of(mir, context, ty, text).map(Shape::Record),
        };
        Ok(records.map(|shape| Self {
            ty,
            text,
            records: shape,
        }))
    }

    /// The records among the arms of the union `ty`. `None` when it has none, and when
    /// no test tells one of its other arms, which an object in the property's place may
    /// then be.
    fn arms(mir: &Mir, context: &EmitContext, ty: TypeId) -> Result<Option<Shape>, EmitError> {
        let Some(arms) = structural_views::stored_arms(mir, &ty) else {
            return Ok(None);
        };
        let scope = structural_views::params_of(mir, ty);
        let (mut records, mut others) = (Vec::new(), Vec::new());
        for (index, arm) in context.arms_as_stored(mir, ty, arms).iter().enumerate() {
            let text = structural_views::scoped_type_text(mir, context, *arm, &scope)?;
            if let Some(record) = HeldRecord::of(mir, context, *arm, &text) {
                records.push((index, record));
            } else if let Some(test) = super::admitted_text(mir, ERASED, *arm) {
                others.push(test);
            } else {
                return Ok(None);
            }
        }
        Ok((!records.is_empty()).then(|| Shape::Union {
            name: context.union_name(mir, ty),
            records,
            others,
        }))
    }

    /// `value`, a kept object, at this type: itself when it is one of the records, else
    /// a stand-in.
    pub(super) fn taken(&self, value: &str) -> String {
        match &self.records {
            Shape::Record(record) => format!(
                "smelt_stand_in({value}, |smelt_record: &{}| {})",
                self.text, record.cell
            ),
            Shape::Union { name, records, .. } => {
                let arms: Vec<_> = records
                    .iter()
                    .map(|(index, record)| {
                        format!(
                            "{name}::M{index}(smelt_record) => smelt_stands_for(&{}, smelt_object), ",
                            record.cell
                        )
                    })
                    .collect();
                format!(
                    "smelt_stand_in_arm({value}, |smelt_held: &{}, smelt_object| match smelt_held {{ {}#[allow(unreachable_patterns)] _ => {{}} }})",
                    self.text,
                    arms.concat()
                )
            }
        }
    }
}

/// A test that the erased value a store method was given is one its field, of the type
/// `held`, takes as it is: an absence of the type, an instance of a record it holds, or
/// a value of another arm of its union. `None` when the field holds no record.
pub(crate) fn instance_test(
    mir: &Mir,
    context: &EmitContext,
    held: (TypeId, &str),
) -> Result<Option<String>, EmitError> {
    let Some(present) = Held::of(mir, context, held)? else {
        return Ok(None);
    };
    let mut tests = Vec::new();
    let mut ty = held.0;
    while ty != present.ty
        && let Some(Type::Optional(inner, absence)) = mir.types.get(ty)
    {
        tests.push(format!("matches!({ERASED}, {})", absent_text(*absence)));
        ty = *inner;
    }
    match &present.records {
        Shape::Record(record) => tests.push(record.instance_test(mir, context)?),
        Shape::Union {
            records, others, ..
        } => {
            for (_, record) in records {
                tests.push(record.instance_test(mir, context)?);
            }
            tests.extend(others.iter().cloned());
        }
    }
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
    if Held::of(mir, context, (field.ty, text))?.is_none() {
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

/// The type arguments of the instances of `owner`, and of the classes whose objects may be
/// one.
fn instance_args(mir: &Mir, owner: Symbol) -> impl Iterator<Item = TypeId> {
    let kin: HashSet<_> = hierarchy(mir, owner).into_iter().chain([owner]).collect();
    let args = mir.types.all().iter().filter_map(move |ty| {
        if let Type::Class { name, args } = ty {
            kin.contains(name).then_some(args)
        } else {
            None
        }
    });
    args.flatten().copied()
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
                structural_views::stored_properties(mir, record)
                    .into_iter()
                    .flatten()
                    .find(|field| field.name.0 == *name)
                    .map(|field| field.ty)
            };
            // One it does not declare has the types of the views that do.
            if let Some(own) = declared(Symbol(*owner)) {
                types.push(own);
                // `value: T` holds what `T` is in an instance.
                if mentions_param(&mir.types, own) {
                    types.extend(instance_args(mir, Symbol(*owner)));
                }
            } else {
                let seen = views.targets(Symbol(*owner)).iter();
                types.extend(seen.filter_map(|target| declared(*target)));
            }
        }
        let mut found = BTreeSet::new();
        for ty in types {
            let held = smelt_hir::type_normalize::peel_optional(&mir.types, ty).0;
            let arms = match mir.types.get(held) {
                Some(Type::Union(arms)) => arms.as_slice(),
                _ => &[held],
            };
            for arm in arms {
                let Some(Type::Class { name: record, .. }) = mir.types.get(*arm) else {
                    continue;
                };
                for kin in hierarchy(mir, *record).into_iter().chain([*record]) {
                    found.insert(kin.0);
                    found.extend(views.targets(kin).iter().map(|target| target.0));
                }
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
