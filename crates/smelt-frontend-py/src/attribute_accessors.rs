//! Attributes of a class that a class below gives as a property.
//!
//! ```python
//! class Shape:
//!     area: float
//!
//! class Square(Shape):
//!     @property
//!     def area(self) -> float: ...
//! ```
//!
//! `shape.area` reads what the class of the instance has under that name, so
//! `Shape` answers for it through a getter and a setter that `Square` overrides,
//! as a hand-written port would write it. Its field keeps the value of the
//! instances that have one, under a name of its own.
//!
//! `Square` gets its overrides where it is lowered
//! (`lowering/property_overrides.rs`). Whether an attribute needs a getter is
//! known once every class is, so [`finish_attribute_accessors`] adds those of
//! `Shape` last. MIR runs a getter and a setter wherever the program reads and
//! stores the attribute.
//!
//! What the program reads of a `Shape` is the property of `Shape`, under a name
//! of its own: a method of `Shape` is emitted for a `Square` too, and there the
//! name `area` finds the property of `Square`, which may have another type.

#![allow(
    clippy::redundant_pub_crate,
    reason = "module-private helpers are shared with the lowering through crate visibility"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Body, Class, ClassKind, Crate, Descriptor, Expr, ExprKind, Function, FunctionOwner, Item,
    ItemId, LocalDecl, Param, Stmt, Symbol, SynthesizedName, Type, TypeId,
};

/// The names behind the attribute `attribute` that the class `class` declares.
pub(crate) struct AccessorNames {
    /// Its field.
    pub(crate) held: Symbol,
    /// The property that is the attribute of this class.
    pub(crate) slot: Symbol,
    /// Its getter.
    pub(crate) getter: Symbol,
    /// Its setter.
    pub(crate) setter: Symbol,
}

/// The names behind the attribute `attribute` of the class `class`.
pub(crate) fn accessor_names(krate: &mut Crate, class: Symbol, attribute: Symbol) -> AccessorNames {
    let text = |symbol: Symbol| {
        krate
            .symbols
            .get(symbol)
            .unwrap_or_default()
            .replace('.', "_")
    };
    let (owner, name) = (text(class), text(attribute));
    let mut intern = |spelling: String| {
        krate
            .symbols
            .intern_synthesized(&SynthesizedName::new(spelling))
    };
    AccessorNames {
        held: intern(format!("__smelt_held_{name}")),
        slot: intern(format!("__smelt_slot_{name}_of_{owner}")),
        getter: intern(format!("__smelt_get_{name}_of_{owner}")),
        setter: intern(format!("__smelt_set_{name}_of_{owner}")),
    }
}

/// One attribute that needs a getter and a setter.
struct Accessed {
    /// The class that declares it.
    class: ItemId,
    /// Its name.
    attribute: Symbol,
    /// Its type, as the class keeps it.
    ty: TypeId,
    /// The names of its field and its functions.
    names: AccessorNames,
}

/// Put a getter and a setter before each attribute of a class in `krate` that a
/// class below gives as a property. Call it once, after the last module.
pub fn finish_attribute_accessors(krate: &mut Crate) {
    let methods = krate.items.iter().filter_map(|item| match item {
        Item::Function(function) if matches!(function.owner, FunctionOwner::ClassMethod { .. }) => {
            Some(function.name)
        }
        _ => None,
    });
    let overridden = methods.collect::<HashSet<_>>();
    let mut declared = Vec::new();
    for (index, item) in krate.items.iter().enumerate() {
        if let (Item::Class(class), Ok(id)) = (item, u32::try_from(index)) {
            declared.extend(
                class
                    .fields
                    .iter()
                    .map(|field| (ItemId(id), class.name, field.name, field.ty)),
            );
        }
    }
    let mut slots = HashMap::new();
    for (class, class_name, attribute, ty) in declared {
        let names = accessor_names(krate, class_name, attribute);
        if overridden.contains(&names.getter) {
            slots.insert((class_name, attribute), names.slot);
            add_accessors(
                krate,
                &Accessed {
                    class,
                    attribute,
                    ty,
                    names,
                },
            );
        }
    }
    if !slots.is_empty() {
        name_slots(krate, &slots);
    }
    crate::protocol_accessors::ask_methods_of_protocols(krate, &overridden);
}

/// Have every use of an attribute in `slots`, by its class and its name, name
/// the property that is it.
fn name_slots(krate: &mut Crate, slots: &HashMap<(Symbol, Symbol), Symbol>) {
    let named = krate.items.iter().filter_map(|item| match item {
        Item::Class(class) => Some((class.name, class.as_ref())),
        _ => None,
    });
    let classes = named.collect::<HashMap<_, _>>();
    let slot_of = |class: Symbol, attribute: Symbol| {
        let bases = |name: Symbol| {
            classes
                .get(&name)
                .map_or_default(|found| found.program_bases())
        };
        let mro = smelt_hir::mro::linearize(class, &bases).ok()?;
        let has = |name: &Symbol| {
            classes.get(name).is_some_and(|found| {
                found
                    .descriptors
                    .iter()
                    .any(|property| property.name == attribute)
                    || found.fields.iter().any(|field| field.name == attribute)
            })
        };
        slots.get(&(mro.into_iter().find(has)?, attribute)).copied()
    };
    let attributes = slots
        .keys()
        .map(|(_, attribute)| *attribute)
        .collect::<HashSet<_>>();
    let bounds = crate::param_bounds::ParamBounds::of(krate);
    for (at, body) in krate.bodies.iter_mut().enumerate() {
        let uses = body.exprs.iter().enumerate().filter_map(|(index, expr)| {
            let ExprKind::Field { receiver, field } = expr.kind else {
                return None;
            };
            let receiver_ty = body
                .exprs
                .get(usize::try_from(receiver.0).ok()?)
                .filter(|_| attributes.contains(&field))?
                .ty;
            let (name, _) = bounds.attributes_of(&krate.types, at, receiver_ty)?;
            Some((index, slot_of(name, field)?))
        });
        for (index, slot) in uses.collect::<Vec<_>>() {
            if let Some(Expr {
                kind: ExprKind::Field { field, .. },
                ..
            }) = body.exprs.get_mut(index)
            {
                *field = slot;
            }
        }
    }
}

/// Give `accessed` its getter and its setter.
fn add_accessors(krate: &mut Crate, accessed: &Accessed) {
    let pushed = [false, true].map(|stores| push_accessor(krate, accessed, stores));
    let [Some(getter), Some(setter)] = pushed else {
        return;
    };
    let Some(class) = class_mut(krate, accessed.class) else {
        return;
    };
    for field in class
        .fields
        .iter_mut()
        .filter(|field| field.name == accessed.attribute)
    {
        field.name = accessed.names.held;
    }
    if let ClassKind::DataclassLike {
        compared: Some(compared),
        ..
    } = &mut class.kind
    {
        for name in compared
            .iter_mut()
            .filter(|name| **name == accessed.attribute)
        {
            *name = accessed.names.held;
        }
    }
    class.methods.extend([getter, setter]);
    let property = |name: Symbol| Descriptor {
        name,
        read_ty: accessed.ty,
        write_ty: Some(accessed.ty),
        getter: Some(getter),
        setter: Some(setter),
        data_descriptor: true,
        is_static: false,
        value_fields: Vec::new(),
    };
    class
        .descriptors
        .extend([accessed.attribute, accessed.names.slot].map(property));
    for module in krate
        .modules
        .iter_mut()
        .filter(|module| module.items.contains(&accessed.class))
    {
        module.items.extend([getter, setter]);
    }
}

/// The class `id` names.
fn class_mut(krate: &mut Crate, id: ItemId) -> Option<&mut Class> {
    match krate.items.get_mut(usize::try_from(id.0).ok()?)? {
        Item::Class(class) => Some(class),
        _ => None,
    }
}

/// Add the getter of `accessed` or, with `stores`, its setter: the function of
/// an instance that keeps the attribute in its field.
fn push_accessor(krate: &mut Crate, accessed: &Accessed, stores: bool) -> Option<ItemId> {
    let (class, span, type_params) = {
        let class = class_mut(krate, accessed.class)?;
        (
            class.name,
            class.span,
            class
                .type_params
                .iter()
                .map(|param| param.name)
                .collect::<Vec<_>>(),
        )
    };
    let args = type_params
        .into_iter()
        .map(|name| krate.types.intern(Type::TypeParam { name }))
        .collect();
    let class_ty = krate.types.intern(Type::Class { name: class, args });
    let none_ty = krate.types.intern(Type::UNDEFINED);
    let mut body = Body::new(None, span);
    let mut declare = |text: &str, ty: TypeId, arena: &mut Body| {
        let name = krate.symbols.intern(text);
        let local = arena.push_local(LocalDecl {
            name: Some(name),
            ty,
            mutable: false,
            span,
        });
        arena.params.push(local);
        (
            Param {
                name,
                local,
                ty,
                span,
            },
            arena.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span,
            }),
        )
    };
    let (receiver_param, receiver) = declare("self", class_ty, &mut body);
    let mut params = vec![receiver_param];
    let given = stores.then(|| {
        let (param, value) = declare("value", accessed.ty, &mut body);
        params.push(param);
        value
    });
    let place = body.push_expr(Expr {
        kind: ExprKind::Field {
            receiver,
            field: accessed.names.held,
        },
        ty: accessed.ty,
        span,
    });
    body.push_stmt(
        given.map_or(Stmt::Return(Some(place)), |stored| Stmt::Assign {
            target: place,
            value: stored,
        }),
    );
    let method = if stores {
        accessed.names.setter
    } else {
        accessed.names.getter
    };
    let body_id = krate.push_body(body);
    Some(krate.push_item(Item::Function(Function {
        name: method,
        span,
        type_params: Vec::new(),
        params,
        rest: None,
        required_params: None,
        length: None,
        return_ty: if stores { none_ty } else { accessed.ty },
        is_async: false,
        is_test: false,
        body: Some(body_id),
        owner: FunctionOwner::ClassMethod { class, method },
    })))
}
