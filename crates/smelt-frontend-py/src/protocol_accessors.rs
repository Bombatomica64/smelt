//! Attributes a protocol asks for that an instance may answer with a property.
//!
//! ```python
//! class HasArea(Protocol):
//!     area: float
//!
//! class Square:
//!     @property
//!     def area(self) -> float: ...
//! ```
//!
//! A protocol reaches its attributes as values in the instance. A `Square` has
//! none there, and neither has an instance that was given no `area` yet. So where
//! the program has such a class, each class with the attribute gets a method that
//! reads it and one that stores it (`lowering/property_overrides.rs`), and once
//! every class is lowered the protocol asks for the methods instead, as the trait
//! of a hand-written port would.

#![allow(
    clippy::redundant_pub_crate,
    reason = "module-private helpers are shared with the lowering through crate visibility"
)]

use std::collections::{BTreeMap, HashMap, HashSet};

use smelt_hir::{
    Absence, Body, Crate, Expr, ExprId, ExprKind, Field, FunctionType, Item, MethodSig, ParamSig,
    Span, Stmt, Symbol, SynthesizedName, Type, TypeId, TypeInterner, Visibility,
};

/// The methods by which a protocol reaches one attribute.
#[derive(Clone, Copy)]
pub(crate) struct ProtocolAccessors {
    /// The one that reads it.
    pub(crate) read: Symbol,
    /// The one that stores it.
    pub(crate) store: Symbol,
}

/// The methods by which a protocol reaches the attribute `attribute`.
pub(crate) fn protocol_accessors(krate: &mut Crate, attribute: Symbol) -> ProtocolAccessors {
    let name = krate.symbols.get(attribute).unwrap_or_default().to_owned();
    let mut intern = |half: &str| {
        krate
            .symbols
            .intern_synthesized(&SynthesizedName::new(format!("__smelt_{half}_{name}")))
    };
    ProtocolAccessors {
        read: intern("read"),
        store: intern("store"),
    }
}

/// What the protocols ask for by a method: the attributes, by the protocol and
/// the name.
type AskedAttributes = HashMap<(Symbol, Symbol), ProtocolAccessors>;

/// Have the protocols of `krate` ask for a method that reads and one that stores
/// each attribute the classes have such `methods` for.
pub(crate) fn ask_methods_of_protocols(krate: &mut Crate, methods: &HashSet<Symbol>) {
    let mut asked = AskedAttributes::new();
    let value_name = krate.symbols.intern("value");
    for index in 0..krate.items.len() {
        let Some(Item::Interface(interface)) = krate.items.get(index) else {
            continue;
        };
        let (protocol, declared) = (interface.name, interface.fields.clone());
        let written = interface
            .methods
            .iter()
            .map(|method| {
                (
                    method.name,
                    method.params.first().map(|param| param.ty),
                    method.return_ty,
                )
            })
            .collect::<Vec<_>>();
        let (mut fields, mut signatures) = (Vec::with_capacity(declared.len()), Vec::new());
        for field in declared {
            let accessors = protocol_accessors(krate, field.name);
            if !methods.contains(&accessors.read)
                && !written.iter().any(|(name, ..)| *name == accessors.read)
            {
                fields.push(field);
                continue;
            }
            asked.insert((protocol, field.name), accessors);
            let none_ty = krate.types.intern(Type::UNDEFINED);
            // A property of the protocol asks for the methods it writes.
            let own = written
                .iter()
                .copied()
                .filter(|(name, ..)| [accessors.read, accessors.store].contains(name))
                .collect::<Vec<_>>();
            let is_property = !own.is_empty();
            let both = [
                (accessors.read, None, field.ty),
                (accessors.store, Some(field.ty), none_ty),
            ];
            for (name, param, return_ty) in if is_property { own } else { both.to_vec() } {
                let ty = method_type(&mut krate.types, param, return_ty);
                fields.push(Field {
                    name,
                    ty,
                    visibility: Visibility::Public,
                    optional: false,
                    span: field.span,
                });
                if is_property {
                    continue;
                }
                signatures.push(MethodSig {
                    name,
                    params: param
                        .map(|given| ParamSig {
                            name: value_name,
                            ty: given,
                            span: field.span,
                        })
                        .into_iter()
                        .collect(),
                    rest: None,
                    required_params: Some(usize::from(param.is_some())),
                    return_ty,
                    visibility: Visibility::Public,
                    is_async: false,
                    span: field.span,
                });
            }
        }
        if let Some(Item::Interface(changed)) = krate.items.get_mut(index) {
            changed.fields = fields;
            changed.methods.extend(signatures);
        }
    }
    if !asked.is_empty() {
        call_asked_methods(krate, &asked);
    }
}

/// The type of a method that takes a `param` and answers a `return_ty`.
fn method_type(types: &mut TypeInterner, param: Option<TypeId>, return_ty: TypeId) -> TypeId {
    types.intern(Type::Function(FunctionType {
        params: param.into_iter().collect(),
        rest: None,
        required_params: Some(usize::from(param.is_some())),
        mutable_params: Vec::new(),
        return_ty,
        is_async: false,
        may_throw: false,
    }))
}

/// Have every read and store of an attribute in `asked` call its method.
fn call_asked_methods(krate: &mut Crate, asked: &AskedAttributes) {
    let extended = krate.items.iter().filter_map(|item| match item {
        Item::Interface(interface) => Some((
            interface.name,
            interface
                .extends
                .iter()
                .map(|parent| parent.parent)
                .collect::<Vec<_>>(),
        )),
        _ => None,
    });
    let parents = extended.collect::<HashMap<_, _>>();
    let bounds = crate::param_bounds::ParamBounds::of(krate);
    let mut bodies = std::mem::take(&mut krate.bodies);
    for (at, body) in bodies.iter_mut().enumerate() {
        let named = (0..body.exprs.len()).filter_map(|index| {
            let expr = body.exprs.get(index)?;
            let ExprKind::Field { receiver, field } = expr.kind else {
                return None;
            };
            let receiver_ty = body.exprs.get(usize::try_from(receiver.0).ok()?)?.ty;
            let (name, is_bound) = bounds.attributes_of(&krate.types, at, receiver_ty)?;
            Some((
                index,
                AttributeUse {
                    receiver,
                    is_bound,
                    accessors: accessors_of(asked, &parents, (name, field))?,
                    ty: expr.ty,
                    span: expr.span,
                },
            ))
        });
        let uses = named.collect::<BTreeMap<_, _>>();
        if !uses.is_empty() {
            call_in_body(body, &uses, &mut krate.types);
        }
    }
    krate.bodies = bodies;
}

/// The methods for `attribute`, a protocol and a name, asked for by the protocol
/// or by one it extends.
fn accessors_of(
    asked: &AskedAttributes,
    parents: &HashMap<Symbol, Vec<Symbol>>,
    attribute: (Symbol, Symbol),
) -> Option<ProtocolAccessors> {
    let (protocol, name) = attribute;
    asked.get(&attribute).copied().or_else(|| {
        parents
            .get(&protocol)?
            .iter()
            .find_map(|parent| accessors_of(asked, parents, (*parent, name)))
    })
}

/// A read or a store of an attribute through a protocol.
struct AttributeUse {
    /// The value of the protocol type.
    receiver: ExprId,
    /// Whether that value is of a type parameter the protocol bounds, whose class
    /// has the methods itself.
    is_bound: bool,
    /// The methods for the attribute.
    accessors: ProtocolAccessors,
    /// The type of the attribute.
    ty: TypeId,
    /// Where it is.
    span: Span,
}

/// Have `body` call the methods for its `uses`, each by its expression's index.
fn call_in_body(body: &mut Body, uses: &BTreeMap<usize, AttributeUse>, types: &mut TypeInterner) {
    let use_at = |place: ExprId| uses.get(&usize::try_from(place.0).ok()?);
    for index in 0..body.stmts.len() {
        let Some(&Stmt::Assign { target, value }) = body.stmts.get(index) else {
            continue;
        };
        let Some(stored) = use_at(target) else {
            continue;
        };
        let answer = types.intern(Type::None(Absence::Undefined));
        let ty = method_type(types, Some(stored.ty), answer);
        let kind = call_of(body, stored, (stored.accessors.store, ty), vec![value]);
        let call = body.push_expr(Expr {
            kind,
            ty: answer,
            span: stored.span,
        });
        if let Some(statement) = body.stmts.get_mut(index) {
            *statement = Stmt::Expr(call);
        }
    }
    for (index, read) in uses {
        let ty = method_type(types, None, read.ty);
        let kind = call_of(body, read, (read.accessors.read, ty), Vec::new());
        if let Some(expr) = body.exprs.get_mut(*index) {
            expr.kind = kind;
        }
    }
}

/// The call of the method `method`, of type `ty`, that `used` stands for.
fn call_of(
    body: &mut Body,
    used: &AttributeUse,
    (method, ty): (Symbol, TypeId),
    args: Vec<ExprId>,
) -> ExprKind {
    if used.is_bound {
        return ExprKind::Method {
            receiver: used.receiver,
            method,
            args,
            type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
        };
    }
    ExprKind::ClosureCall {
        callee: method_of(body, used, method, ty),
        args,
    }
}

/// The method `method`, of type `ty`, of the value `used` reads or stores.
fn method_of(body: &mut Body, used: &AttributeUse, method: Symbol, ty: TypeId) -> ExprId {
    body.push_expr(Expr {
        kind: ExprKind::Field {
            receiver: used.receiver,
            field: method,
        },
        ty,
        span: used.span,
    })
}
