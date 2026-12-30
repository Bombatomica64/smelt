//! The types of what a body reads, where the literal unions are enums already.

use std::collections::HashMap;

use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{Symbol, Type, TypeArgumentValue, TypeArguments, TypeId};

use crate::int_bools::declared_field;
use crate::type_arguments::substitute_and_intern;
use crate::{BodyOwner, FuncId, GlobalProjection, HirOrigin, Mir, Operand, Place};

/// The type of the value `operand` reads in the body `owner`. A constant has none.
pub(super) fn operand_type(mir: &mut Mir, owner: BodyOwner, operand: &Operand) -> Option<TypeId> {
    operand
        .place()
        .and_then(|place| place_type(mir, owner, place))
}

/// The type of what is at `place` in the body `owner`.
pub(super) fn place_type(mir: &mut Mir, owner: BodyOwner, place: &Place) -> Option<TypeId> {
    let local = |of: &Mir, base| Some(of.body(owner)?.local_decl(base)?.ty);
    match place {
        Place::Local(base) => local(mir, *base),
        Place::Field { base, field } => {
            let object = local(mir, *base)?;
            property_type(mir, object, *field)
        }
        Place::Index { base, .. } => element_type(mir, local(mir, *base)?),
        Place::Global { base, projection } => {
            let object = mir.global(*base)?.ty;
            match projection {
                GlobalProjection::Field(field) => property_type(mir, object, *field),
                GlobalProjection::Index { .. } => element_type(mir, object),
            }
        }
    }
}

/// The type at `position` in `ty`, or in what it holds beside an absent value.
pub(super) fn part_type(mir: &Mir, ty: TypeId, position: usize) -> Option<TypeId> {
    let held = peel_optional(&mir.types, ty).0;
    mir.types.get(held)?.children().nth(position)
}

/// The type of an element of the container `ty`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other kind is treated alike, a new one included"
)]
pub(super) fn element_type(mir: &Mir, ty: TypeId) -> Option<TypeId> {
    match mir.types.get(peel_optional(&mir.types, ty).0)? {
        Type::List(item) | Type::Dict(_, item) | Type::JsMap(_, item) => Some(*item),
        Type::Union(arms) => arms.iter().find_map(|arm| element_type(mir, *arm)),
        _ => None,
    }
}

/// The type of the property `field` of an object of type `ty`: the same one for each
/// record of a union.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other kind is treated alike, a new one included"
)]
pub(super) fn property_type(mir: &mut Mir, ty: TypeId, field: Symbol) -> Option<TypeId> {
    let held = peel_optional(&mir.types, ty).0;
    match mir.types.get(held)?.clone() {
        Type::Union(arms) => arms.iter().find_map(|arm| property_type(mir, *arm, field)),
        Type::Dict(_, value) => Some(value),
        Type::Class { name, .. } => {
            let declared = declared_field(mir, name, field)?.ty;
            let mut owners = mir.class_mro(name).into_iter();
            let owner = owners.find(|class| {
                let own = mir.class_named(*class);
                own.is_some_and(|found| found.fields.iter().any(|one| one.name == field))
            });
            let given = class_arguments(mir, held, owner.unwrap_or(name));
            Some(substitute_and_intern(&mut mir.types, declared, &given))
        }
        _ => None,
    }
}

/// What the type parameters of `class` are for an object of type `ty`, which is of it
/// or of a class that extends it.
fn class_arguments(mir: &mut Mir, ty: TypeId, class: Symbol) -> HashMap<Symbol, TypeId> {
    let held = peel_optional(&mir.types, ty).0;
    let Some(Type::Class { name, args }) = mir.types.get(held).cloned() else {
        return HashMap::new();
    };
    let named = |of: &Mir, record, stated: &[TypeId]| -> HashMap<_, _> {
        let params = of.class_named(record).map(|own| &own.type_params);
        let interface = || of.interface_named(record).map(|own| &own.type_params);
        let names = params.or_else(interface).into_iter().flatten();
        names
            .map(|param| param.name)
            .zip(stated.iter().copied())
            .collect()
    };
    let mut given = named(mir, name, &args);
    let mut record = name;
    while record != class {
        let Some(own) = mir.class_named(record) else {
            break;
        };
        let (Some(base), arguments) = (own.base, own.base_args.clone()) else {
            break;
        };
        let passed: Vec<_> = arguments
            .into_iter()
            .map(|arg| substitute_and_intern(&mut mir.types, arg, &given))
            .collect();
        given = named(mir, base, &passed);
        record = base;
    }
    given
}

/// What `function` takes and then gives, where a call states `stated` as its type
/// arguments and calls it on an object of type `object`.
pub(super) fn signature(
    mir: &mut Mir,
    function: FuncId,
    stated: Option<&TypeArguments>,
    object: Option<TypeId>,
) -> Vec<TypeId> {
    let Some(own) = mir.function(function) else {
        return Vec::new();
    };
    let params = own.params.iter();
    let mut types: Vec<_> = params
        .filter_map(|param| own.locals.get(param.index()).map(|local| local.ty))
        .collect();
    types.push(own.return_ty);
    let class = match own.origin {
        HirOrigin::ClassMethod { class, .. } | HirOrigin::ClassConstructor { class, .. } => {
            Some(class)
        }
        HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => None,
    };
    let mut given = match object.zip(class) {
        Some((ty, declaring)) => class_arguments(mir, ty, declaring),
        None => HashMap::new(),
    };
    if let Some(TypeArguments::Each(arguments)) = stated {
        given.extend(
            arguments
                .iter()
                .filter_map(|argument| match argument.value {
                    TypeArgumentValue::Resolved(ty) => Some((argument.param, ty)),
                    TypeArgumentValue::Unresolved(_) => None,
                }),
        );
    }
    if !given.is_empty() {
        for ty in &mut types {
            *ty = substitute_and_intern(&mut mir.types, *ty, &given);
        }
    }
    types
}
