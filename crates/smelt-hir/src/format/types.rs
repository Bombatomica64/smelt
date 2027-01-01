//! Type and item reference formatting helpers.

use crate::ids::{ExprId, ItemId, LocalId, TypeId};
use crate::item::Item;
use crate::krate::Crate;
use crate::ty::Type;

/// Formats an item reference as text.
pub(super) fn item_ref(krate: &Crate, item: ItemId) -> String {
    let Some(item_value) = krate.items.get(item.0 as usize) else {
        return format!("item{}", item.0);
    };

    let name = match item_value {
        Item::Function(function) => krate.symbols.get(function.name),
        Item::Class(class) => krate.symbols.get(class.name),
        Item::Interface(interface) => krate.symbols.get(interface.name),
        Item::TypeAlias(alias) => krate.symbols.get(alias.name),
        Item::Const(item) => krate.symbols.get(item.name),
        Item::MutableGlobal(item) => krate.symbols.get(item.name),
    }
    .unwrap_or("<unknown>");

    format!("@{}({})", item.0, name)
}

/// Formats an item as text.
pub(super) fn item_text(krate: &Crate, item: ItemId) -> String {
    let Some(item_idx) = usize::try_from(item.0).ok() else {
        return format!("invalid-item-{}", item.0);
    };
    let Some(item_value) = krate.items.get(item_idx) else {
        return format!("missing-item-{}", item.0);
    };
    match item_value {
        Item::Function(function) => {
            let name = krate.symbols.get(function.name).unwrap_or("<unknown>");
            let type_params = type_params_text(krate, &function.type_params);
            format!("fn {name}{type_params} owner {:?}", function.owner)
        }
        Item::Class(class) => class_item_text(krate, class),
        Item::Interface(interface) => interface_item_text(krate, interface),
        Item::TypeAlias(alias) => {
            let name = krate.symbols.get(alias.name).unwrap_or("<unknown>");
            format!("type {name} = {}", type_ref(krate, alias.ty))
        }
        Item::Const(const_item) => {
            let name = krate.symbols.get(const_item.name).unwrap_or("<unknown>");
            format!("const {name}: {}", type_ref(krate, const_item.ty))
        }
        Item::MutableGlobal(global_item) => {
            let name = krate.symbols.get(global_item.name).unwrap_or("<unknown>");
            format!("global mut {name}: {}", type_ref(krate, global_item.ty))
        }
    }
}

/// Formats a list of fields as text.
fn fields_text(krate: &Crate, fields: &[crate::item::Field]) -> String {
    fields
        .iter()
        .map(|field| {
            format!(
                "{:?} {}{}: {}",
                field.visibility,
                krate.symbols.get(field.name).unwrap_or("<unknown>"),
                if field.optional { "?" } else { "" },
                type_ref(krate, field.ty)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Formats a class item as text.
fn class_item_text(krate: &Crate, class: &crate::item::Class) -> String {
    let name = krate.symbols.get(class.name).unwrap_or("<unknown>");
    let fields = fields_text(krate, &class.fields);
    let implements = class
        .implements
        .iter()
        .map(|implemented| {
            let name = krate.symbols.get(implemented.parent).unwrap_or("<unknown>");
            if implemented.args.is_empty() {
                name.to_owned()
            } else {
                let args = implemented
                    .args
                    .iter()
                    .map(|arg| type_ref(krate, *arg))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{name}<{args}>")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "class {name} fields [{fields}] constructor {:?} methods {:?} implements [{implements}]",
        class.constructor, class.methods
    )
}

/// Formats an interface item as text.
fn interface_item_text(krate: &Crate, interface: &crate::item::Interface) -> String {
    let name = krate.symbols.get(interface.name).unwrap_or("<unknown>");
    let type_params = type_params_text(krate, &interface.type_params);
    let fields = fields_text(krate, &interface.fields);
    let methods = interface
        .methods
        .iter()
        .map(|method| method_sig_text(krate, method))
        .collect::<Vec<_>>()
        .join(", ");
    format!("interface {name}{type_params} fields [{fields}] methods [{methods}]")
}

/// Formats generic type parameters.
fn type_params_text(krate: &Crate, params: &[crate::item::TypeParamDef]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let params = params
        .iter()
        .map(|param| {
            let name = krate.symbols.get(param.name).unwrap_or("<unknown>");
            let constraint = param
                .constraint
                .map_or_default(|ty| format!(" extends {}", type_ref(krate, ty)));
            let default = param
                .default
                .map_or_default(|ty| format!(" = {}", type_ref(krate, ty)));
            format!("{name}{constraint}{default}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("<{params}>")
}

/// Formats a method signature as text.
fn method_sig_text(krate: &Crate, method: &crate::item::MethodSig) -> String {
    let params = method
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let prefix = if method.rest == Some(index) {
                "..."
            } else {
                ""
            };
            format!(
                "{prefix}{}: {}",
                krate.symbols.get(param.name).unwrap_or("<unknown>"),
                type_ref(krate, param.ty)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{:?} {}({params}) -> {}",
        method.visibility,
        krate.symbols.get(method.name).unwrap_or("<unknown>"),
        type_ref(krate, method.return_ty)
    )
}

/// Formats a type reference as text: a type that is part of itself by the name it is
/// declared with.
pub(super) fn type_ref(krate: &Crate, ty: TypeId) -> String {
    if let Some(name) = krate.types.recursion_name(ty) {
        return krate.symbols.get(name).unwrap_or("<unknown>").to_owned();
    }
    let Some(ty_value) = krate.types.get(ty) else {
        return format!("t{}", ty.0);
    };
    type_text(krate, ty_value)
}

/// Formats a type as text.
pub(super) fn type_text(krate: &Crate, ty: &Type) -> String {
    match ty {
        Type::Bool => "Bool".to_owned(),
        Type::Int => "Int".to_owned(),
        Type::PyInt => "PyInt".to_owned(),
        Type::PyValue => "PyValue".to_owned(),
        Type::Float => "Float".to_owned(),
        Type::FixedInt(width) => width.rust_name().to_owned(),
        Type::BigInt => "BigInt".to_owned(),
        Type::String => "String".to_owned(),
        Type::PyStr => "PyStr".to_owned(),
        Type::Variants(union) => format!("Variants({union})"),
        Type::Symbol => "Symbol".to_owned(),
        Type::PropKey => "PropKey".to_owned(),
        Type::Unknown => "Unknown".to_owned(),
        Type::Never => "Never".to_owned(),
        Type::TypeParam { name } => krate.symbols.get(*name).unwrap_or("<unknown>").to_owned(),
        Type::None(_) => "None".to_owned(),
        Type::List(item) => format!("List<{}>", type_ref(krate, *item)),
        Type::Set(item) => format!("Set<{}>", type_ref(krate, *item)),
        Type::Dict(key, value) => {
            format!(
                "Dict<{}, {}>",
                type_ref(krate, *key),
                type_ref(krate, *value)
            )
        }
        Type::JsMap(key, value) => {
            format!(
                "Map<{}, {}>",
                type_ref(krate, *key),
                type_ref(krate, *value)
            )
        }
        Type::Tuple(items) => {
            let items = items
                .iter()
                .map(|item| type_ref(krate, *item))
                .collect::<Vec<_>>()
                .join(", ");
            format!("({items})")
        }
        Type::Optional(item, absence) => match absence {
            crate::Absence::Undefined => format!("Optional<{}>", type_ref(krate, *item)),
            crate::Absence::Null => format!("Nullable<{}>", type_ref(krate, *item)),
            crate::Absence::Declined => format!("Declinable<{}>", type_ref(krate, *item)),
        },
        Type::Union(items) => items
            .iter()
            .map(|item| type_ref(krate, *item))
            .collect::<Vec<_>>()
            .join(" | "),
        Type::Class { name, args } => {
            let name = krate.symbols.get(*name).unwrap_or("<unknown>");
            if args.is_empty() {
                name.to_owned()
            } else {
                let args = args
                    .iter()
                    .map(|arg| type_ref(krate, *arg))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{name}<{args}>")
            }
        }
        Type::Function(function) => {
            let params = function
                .params
                .iter()
                .enumerate()
                .map(|(index, param)| {
                    let text = type_ref(krate, *param);
                    if function.rest == Some(index) {
                        format!("...{text}")
                    } else {
                        text
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let async_prefix = if function.is_async { "async " } else { "" };
            format!(
                "{async_prefix}fn({params}) -> {}",
                type_ref(krate, function.return_ty)
            )
        }
        Type::Mapped(base) => format!("Mapped<{}>", type_ref(krate, *base)),
        Type::Future(item) => format!("Future<{}>", type_ref(krate, *item)),
        Type::Generator {
            is_async,
            yield_ty,
            return_ty,
            next_ty,
        } => format!(
            "{}Generator<{}, {}, {}>",
            if *is_async { "Async" } else { "" },
            type_ref(krate, *yield_ty),
            type_ref(krate, *return_ty),
            type_ref(krate, *next_ty)
        ),
        Type::GeneratorResult {
            yield_ty,
            return_ty,
        } => format!(
            "GeneratorResult<{}, {}>",
            type_ref(krate, *yield_ty),
            type_ref(krate, *return_ty)
        ),
        // Source spelling: `T[K]`.
        Type::IndexedAccess { object, index } => {
            format!("{}[{}]", type_ref(krate, *object), type_ref(krate, *index))
        }
    }
}

/// Formats a local variable reference as text.
pub(super) fn local_ref(local: LocalId) -> String {
    format!("%{}", local.0)
}

/// Formats an expression reference as text.
pub(super) fn expr_ref(expr: ExprId) -> String {
    format!("#{}", expr.0)
}
