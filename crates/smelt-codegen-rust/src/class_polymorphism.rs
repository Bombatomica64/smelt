//! Polymorphic class handles: one shared object behind every static type of a
//! class hierarchy.
//!
//! # The defect this closes
//!
//! A reference class (`classify::reference_classes`) is a handle
//! `Name(Rc<RefCell<NameInner>>)`, and Smelt used to flatten inheritance: a
//! subclass was its own handle over its own cell carrying a copy of every
//! inherited field. Passing a `Sub` where a `Base` is expected
//! (`const b: Base = sub`, an element of a `Base[]`, a `Base` return) then
//! built a NEW `Base` cell from the subclass's fields
//! (`emitter::coercion::record_adapter`). JavaScript objects have reference
//! identity, so `sub === b` answered `false`, a write through one handle was
//! invisible through the other, and an overridden method slot bound to the
//! original read stale state.
//!
//! # The representation
//!
//! What a hand-porting team would write for a mutable class hierarchy is a
//! trait object over shared storage, so that is what a *polymorphic* class
//! becomes (see [`polymorphic_classes`]):
//!
//! ```text
//! struct Base(Rc<dyn BaseSmeltCell>);            // any instance of Base or below
//! struct BaseInner { count: f64 }
//! struct Sub(Rc<RefCell<SubInner>>);             // a leaf stays concrete
//! struct SubInner { __smelt_base: BaseInner, extra: f64 }   // + Deref to BaseInner
//! trait BaseSmeltCell {
//!     fn borrow(&self) -> Ref<'_, BaseInner>;
//!     fn borrow_mut(&self) -> RefMut<'_, BaseInner>;
//!     fn smelt_any(self: Rc<Self>) -> Rc<dyn Any>;   // checked downcasts
//!     fn smelt_class_name(&self) -> &'static str;     // `instanceof`
//!     fn into_smelt_unknown_as_concrete(self: Rc<Self>) -> SmeltUnknown; // erasure (when the crate erases)
//! }
//! impl BaseSmeltCell for RefCell<BaseInner> { .. }
//! impl BaseSmeltCell for RefCell<SubInner> { .. }  // borrows `&inner.__smelt_base`
//! ```
//!
//! - **Storage nests.** A subclass's inner record holds its base's inner
//!   record as [`BASE_FIELD`] and dereferences to it, so every existing field
//!   access spelling (`self.0.borrow().count`, `.borrow_mut().count = v`) keeps
//!   compiling unchanged on a subclass handle, and the base part of one object
//!   is one place in memory.
//! - **The trait methods are named `borrow`/`borrow_mut`**, so the same
//!   spelling on a polymorphic handle (`b.0.borrow().count`) resolves to the
//!   trait object's method and yields the base view of whatever cell it holds.
//! - **An upcast is an unsizing coercion** of the very same `Rc`
//!   (`Base(sub.0.clone())`): one allocation, so `===` (the cell address),
//!   mutation and the virtual slots the subclass bound at construction all
//!   hold through either handle. An upcast from a polymorphic intermediate
//!   class goes through its trait's `smelt_as_<ancestor>` method.
//! - **A downcast is checked** through `smelt_any` (`Rc<dyn Any>::downcast`)
//!   over the target's concrete classes, falling back to the previous
//!   field-wise conversion when the instance is not one of them (TypeScript's
//!   structural assignability lets a `Base` instance flow to a member-less
//!   `Sub`).
//! - **A field that copies** has a `Cell` beside the `RefCell`, and the trait answers those
//!   of its class (`crate::record_cell`).
//! - **A leaf class stays concrete**: `Sub(Rc<RefCell<SubInner>>)`. Only a
//!   class that has subclasses pays for dynamic dispatch on field access.
//!
//! The hidden `_smelt_class` tag (`crate::class_identity`) is not needed on a
//! polymorphic hierarchy: the cell's concrete type IS the constructed class,
//! answered by `smelt_class_name`.
#![expect(
    clippy::redundant_pub_crate,
    reason = "polymorphism helpers are shared by the storage emitters and the function emitter"
)]

use crate::structural_views::cases::{self, Method};
use std::collections::{HashMap, HashSet};

use smelt_hir::Symbol;
use smelt_mir::{Mir, MirClass, MirField};

use crate::classes::{effective_class_fields, find_class};
use crate::generic_bindings;
use crate::rust::RustExpr;

/// The Rust field of a nested inner record that holds its base's inner record.
pub(crate) const BASE_FIELD: &str = "__smelt_base";

/// The Rust name of the cell trait of a polymorphic class whose handle type is
/// named `type_name`; claimed with the class (`names::plan`).
pub(crate) fn cell_trait_name(type_name: &str) -> String {
    format!("{type_name}SmeltCell")
}

/// The companion name suffixes a reference class claims beside its own name.
pub(crate) const REFERENCE_COMPANIONS: &[&str] = &[
    "Cells",
    "Inner",
    "Shared",
    "SmeltCell",
    "SmeltFields",
    "SmeltStaticSide",
    "SmeltStatics",
    "SmeltView",
    "SmeltViewOf",
];

/// Whether `class` is an instance class (a statics frame is the class VALUE of
/// a per-evaluation class, never an instance a hierarchy holds).
const fn is_instance_class(class: &MirClass) -> bool {
    class.statics_of.is_none()
}

/// The program base class of `class`, if it is a generated class.
fn program_base<'mir>(mir: &'mir Mir, class: &MirClass) -> Option<&'mir MirClass> {
    find_class(mir, class.base?)
}

/// The classes that become polymorphic handles.
///
/// A class is polymorphic when it is an instance reference class with at
/// least one reference subclass: only then can a value of its static type
/// hold an instance of another class. (The heritage rule of
/// `classify::reference_classes` makes a reference class's whole chain
/// reference classes, so every subclass of one is a reference class too.)
///
/// Every such hierarchy nests, whatever its subclasses do with the base:
/// - a subclass fixing a base type parameter a callable slot takes bare
///   (`class Year extends Parser<number>` over `validate: (value: T) =>
///   boolean`) stores the slot at the declaring level's ABI (`Fn(&f64)`), and
///   every value and call it builds for the slot is bridged to that ABI
///   (`emitter::record_slot_abi`);
/// - a subclass redeclaring an inherited field narrower (`declare food:
///   string` over `food: string | number`) reads the one stored property
///   through a checked downcast and writes it through an upcast
///   ([`redeclared_field_storage`], `emitter::redeclared_field`).
pub(crate) fn polymorphic_classes(mir: &Mir, references: &HashSet<Symbol>) -> HashSet<Symbol> {
    let eligible = |class: &MirClass| is_instance_class(class) && references.contains(&class.name);
    let mut polymorphic = HashSet::new();
    for class in &mir.classes {
        if !eligible(class) {
            continue;
        }
        // A multiple-inheritance hierarchy: every ancestor along the MRO,
        // through any base, can hold an instance of this class.
        if mir.in_multiple_inheritance_hierarchy(class.name) {
            for ancestor in mir.class_mro(class.name).into_iter().skip(1) {
                if find_class(mir, ancestor).is_some_and(eligible) {
                    polymorphic.insert(ancestor);
                }
            }
            continue;
        }
        let mut current = class;
        let mut seen = HashSet::from([class.name]);
        while let Some(base) = program_base(mir, current) {
            if !seen.insert(base.name) || !eligible(base) {
                break;
            }
            polymorphic.insert(base.name);
            current = base;
        }
    }
    polymorphic
}

/// The base whose inner record `class`'s inner record nests, when its base is
/// polymorphic.
pub(crate) fn nested_base(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
) -> Option<Symbol> {
    let found = find_class(mir, class)?;
    // A multiple-inheritance hierarchy stores flat records: no single base
    // record could be nested (`docs/design/python-multiple-inheritance.md`).
    if !is_instance_class(found) || mir.in_multiple_inheritance_hierarchy(class) {
        return None;
    }
    let base = found.base?;
    polymorphic.contains(&base).then_some(base)
}

/// The fields `class`'s OWN inner record stores: every effective field when
/// it does not nest, else only the ones its nested base does not already
/// store (its own declarations, and the members a merged interface adds).
pub(crate) fn level_fields(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: &MirClass,
) -> Vec<MirField> {
    let effective = effective_class_fields(mir, class);
    let Some(base) =
        nested_base(mir, polymorphic, class.name).and_then(|base| find_class(mir, base))
    else {
        return effective;
    };
    let inherited: HashSet<Symbol> = effective_class_fields(mir, base)
        .into_iter()
        .map(|field| field.name)
        .collect();
    effective
        .into_iter()
        .filter(|field| !inherited.contains(&field.name))
        .collect()
}

/// Whether `class`'s cell is held by a polymorphic handle: it is polymorphic
/// itself, or an ancestor is (it nests one under single inheritance, or
/// implements its cell trait flat in a multiple-inheritance hierarchy).
pub(crate) fn in_polymorphic_hierarchy(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
) -> bool {
    polymorphic.contains(&class) || !polymorphic_ancestors(mir, polymorphic, class).is_empty()
}

/// The polymorphic strict ancestors of `class`, nearest first.
pub(crate) fn polymorphic_ancestors(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
) -> Vec<Symbol> {
    if mir.in_multiple_inheritance_hierarchy(class) {
        return mir
            .class_mro(class)
            .into_iter()
            .skip(1)
            .filter(|ancestor| polymorphic.contains(ancestor))
            .collect();
    }
    let mut ancestors = Vec::new();
    let mut current = class;
    let mut seen = HashSet::from([class]);
    while let Some(base) = nested_base(mir, polymorphic, current) {
        if !seen.insert(base) {
            break;
        }
        ancestors.push(base);
        current = base;
    }
    ancestors
}

/// `class` and every instance class below it, in declaration order: the
/// concrete cell types a handle of `class` can hold.
pub(crate) fn concrete_classes(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
) -> Vec<Symbol> {
    mir.classes
        .iter()
        .filter(|candidate| is_instance_class(candidate))
        .filter(|candidate| {
            candidate.name == class
                || polymorphic_ancestors(mir, polymorphic, candidate.name).contains(&class)
        })
        .map(|candidate| candidate.name)
        .collect()
}

/// How one class's reference storage is laid out under polymorphism.
pub(crate) struct ClassLayout {
    /// Whether the handle holds `Rc<dyn <Name>SmeltCell>` (the class has
    /// subclasses) rather than its own concrete cell.
    pub(crate) polymorphic: bool,
    /// The nested base inner record's type (`BaseInner<..>`), when the class
    /// nests its base.
    pub(crate) nested_base_type: Option<String>,
    /// The fields this level's inner record declares itself.
    pub(crate) level_fields: Vec<MirField>,
    /// The cell traits this class's cell implements: its own (first, when
    /// polymorphic) and each polymorphic ancestor's.
    pub(crate) cell_impls: Vec<CellImpl>,
    /// The source name `instanceof` and erasure report for this class.
    pub(crate) class_name_literal: String,
}

/// One `impl <A>SmeltCell<..> for RefCell<<C>Inner<..>>`.
pub(crate) struct CellImpl {
    /// The trait as referenced from the implementing class's scope
    /// (`BaseSmeltCell<JsString>`).
    pub(crate) trait_ref: String,
    /// The ancestor's inner record at those arguments (`BaseInner<JsString>`).
    pub(crate) inner_view: String,
    /// The `Cell`s of its fields (`crate::record_cell`), if some have one.
    pub(crate) cells_view: Option<String>,
    /// The upcasts to each polymorphic strict ancestor of the trait's class and
    /// to each view of it, in the implementing class's scope.
    pub(crate) upcasts: Vec<Upcast>,
    /// The method that says whether a closure stored on the instance is shared,
    /// for a class with such closures (`emitter::weak_receiver`).
    pub(crate) closure_check: Option<Method>,
    /// Which function is the class's method, for each slot that may hold another
    /// ([`slot_methods`]).
    pub(crate) slot_methods: Vec<Method>,
    /// In a multiple-inheritance hierarchy, the `impl <A>SmeltFields for
    /// <C>Inner` the trait's field view needs ([`fields_impl_text`]).
    pub(crate) fields_impl: Option<String>,
}

/// A method of a cell that answers the same object as another handle holds it.
pub(crate) struct Upcast {
    /// Its name.
    method: String,
    /// The type it answers.
    answers: String,
    /// The cell `self` as that type.
    value: String,
}

/// The Rust name of the field-view trait of polymorphic class `type_name` in a
/// multiple-inheritance hierarchy (`docs/design/python-multiple-inheritance.md`):
/// one accessor pair per effective field, implemented by the inner record of
/// every class deriving from it.
pub(crate) fn fields_trait_name(type_name: &str) -> String {
    format!("{type_name}SmeltFields")
}

/// Whether `class`'s cell trait lends a field view (`dyn <A>SmeltFields`)
/// instead of its own inner record: a polymorphic class of a
/// multiple-inheritance hierarchy, whose subclasses store flat records no
/// single inner record is a part of.
pub(crate) fn lends_field_view(mir: &Mir, polymorphic: &HashSet<Symbol>, class: Symbol) -> bool {
    polymorphic.contains(&class) && mir.in_multiple_inheritance_hierarchy(class)
}

/// The accessor pair of `field` in a field-view trait: the reader is the
/// field's Rust name, the writer that name with `_mut`.
pub(crate) fn field_accessor_names(field_text: &str) -> (String, String) {
    let bare = field_text.strip_prefix("r#").unwrap_or(field_text);
    (field_text.to_owned(), format!("{bare}_mut"))
}

/// The class whose field-view trait declares the accessors of `field` for a
/// handle of class `class`: the furthest class of `class`'s MRO that lends a
/// field view and has the field. Each field's accessors are declared by one
/// trait only, which the views below it extend, so a record implementing
/// several views (a diamond) has one accessor per field.
pub(crate) fn field_view_owner(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
    field: Symbol,
) -> Option<Symbol> {
    mir.class_mro(class).into_iter().rev().find(|ancestor| {
        lends_field_view(mir, polymorphic, *ancestor)
            && find_class(mir, *ancestor).is_some_and(|found| {
                effective_class_fields(mir, found)
                    .iter()
                    .any(|candidate| candidate.name == field)
            })
    })
}

/// The fields whose accessors `class`'s field-view trait declares itself
/// ([`field_view_owner`] is `class`), with their Rust names and types in
/// `class`'s scope (a multiple-inheritance class has no type parameters).
fn field_view_members(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
) -> Result<Vec<(String, String)>, crate::EmitError> {
    let mut members = Vec::new();
    let mut accessors = HashSet::new();
    let polymorphic = context.polymorphic_classes();
    for field in effective_class_fields(mir, class) {
        if field_view_owner(mir, polymorphic, class.name, field.name) != Some(class.name) {
            continue;
        }
        let text = context.names().field_text(mir, field.name);
        let ty = crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
            mir,
            context,
            field.ty,
            &crate::type_substitution::TypeSubstitution::lexical(&HashSet::new()),
        )?;
        let (get, get_mut) = field_accessor_names(&text);
        if !accessors.insert(get) || !accessors.insert(get_mut) {
            return Err(crate::EmitError::new(format!(
                "the field accessors of `{text}` collide with another field's in a multiple-inheritance hierarchy"
            )));
        }
        members.push((text, ty));
    }
    Ok(members)
}

/// The place of `field` in the borrowed record `guard` of a `class` handle
/// (`guard` is `self.0.borrow()` or a binding of one): `guard.field`, or,
/// when `class` lends a field view, the owning trait's accessor
/// (`(*OwnerSmeltFields::field(&*guard))`); with `mutable` the writer over a
/// `borrow_mut()` guard. One read from a `Cell` of its own is read off the `cell` that
/// `guard` borrows.
pub(crate) fn guard_field_place(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
    (cell, guard): (&str, &str),
    field: Symbol,
    mutable: bool,
) -> String {
    let field_text = context.names().field_text(mir, field);
    let polymorphic = context.polymorphic_classes();
    if lends_field_view(mir, polymorphic, class)
        && let Some(owner) = field_view_owner(mir, polymorphic, class, field)
        && let Ok(owner_type) = context.names().type_name(owner)
    {
        let owner_trait = fields_trait_name(owner_type.as_str());
        let (get, get_mut) = field_accessor_names(&field_text);
        return if mutable {
            format!("(*{owner_trait}::{get_mut}(&mut *{guard}))")
        } else {
            format!("(*{owner_trait}::{get}(&*{guard}))")
        };
    }
    crate::record_cell::held_place(mir, context, class, (cell, guard), field)
}

/// The field-view trait declaration of `class` (see [`fields_trait_name`]).
fn fields_trait_declaration(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
    type_name: &str,
) -> Result<String, crate::EmitError> {
    let mut methods = Vec::new();
    for (field, ty) in field_view_members(mir, context, class)? {
        let (get, get_mut) = field_accessor_names(&field);
        methods.push(format!("fn {get}(&self) -> &{ty};"));
        methods.push(format!("fn {get_mut}(&mut self) -> &mut {ty};"));
    }
    // The views of its field-view ancestors, whose accessors it does not
    // redeclare.
    let mut supertraits = vec!["::std::fmt::Debug".to_owned()];
    for ancestor in mir.class_mro(class.name).into_iter().skip(1) {
        if lends_field_view(mir, context.polymorphic_classes(), ancestor) {
            supertraits.push(fields_trait_name(
                context.names().type_name(ancestor)?.as_str(),
            ));
        }
    }
    Ok(format!(
        "/// The fields of any instance of `{type_name}` or of a class deriving from it.\n#[allow(dead_code, non_snake_case)]\ntrait {}: {} {{ {} }}",
        fields_trait_name(type_name),
        supertraits.join(" + "),
        methods.join(" ")
    ))
}

/// `impl <trait_class>SmeltFields for <inner>`: each accessor lends the
/// record's own field of that name (the record is flat).
///
/// A field the record declares at another type than the view does (two
/// classes of one MRO declaring it differently) is refused: no accessor can
/// lend it at both.
fn fields_impl_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    trait_class: &MirClass,
    trait_type: &str,
    record: &MirClass,
    inner: &str,
) -> Result<String, crate::EmitError> {
    let record_fields = effective_class_fields(mir, record);
    for field in effective_class_fields(mir, trait_class) {
        if record_fields
            .iter()
            .any(|own| own.name == field.name && own.ty != field.ty)
        {
            return Err(crate::EmitError::new(format!(
                "multiple inheritance: field `{}` is declared at different types by classes of one method resolution order",
                context.names().field_text(mir, field.name)
            )));
        }
    }
    let mut methods = Vec::new();
    for (field, ty) in field_view_members(mir, context, trait_class)? {
        let (get, get_mut) = field_accessor_names(&field);
        methods.push(format!("fn {get}(&self) -> &{ty} {{ &self.{field} }}"));
        methods.push(format!(
            "fn {get_mut}(&mut self) -> &mut {ty} {{ &mut self.{field} }}"
        ));
    }
    Ok(format!(
        "impl {} for {inner} {{ {} }}",
        fields_trait_name(trait_type),
        methods.join(" ")
    ))
}

/// The upcast method a cell trait carries toward its polymorphic ancestor
/// whose handle type is named `ancestor_type_name`.
pub(crate) fn upcast_method_name(ancestor_type_name: &str) -> String {
    format!("smelt_as_{ancestor_type_name}")
}

/// Render `<args>` of `ancestor` (its carried positions) read in `class`'s
/// scope, with `class`'s parameters `scoped` in scope.
pub(crate) fn ancestor_args_text(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
    ancestor: &MirClass,
    scoped: &HashSet<Symbol>,
) -> Result<String, crate::EmitError> {
    let substitution = crate::classes::inherited_type_substitution(mir, class, ancestor.name);
    let given = ancestor
        .type_params
        .iter()
        .map(|param| substitution.get(&param.name).copied())
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            crate::EmitError::new(
                "a polymorphic ancestor's type parameter has no argument in a subclass",
            )
        })?;
    let rendered = crate::emitter::record_absence::listed_args(
        mir,
        context,
        ancestor.name,
        &given,
        &crate::type_substitution::TypeSubstitution::lexical(scoped),
    )?;
    let args = context
        .type_param_elision()
        .retain_carried(ancestor.name, rendered);
    Ok(if args.is_empty() {
        String::new()
    } else {
        format!("<{}>", args.join(", "))
    })
}

/// Compute `class`'s layout, or `None` when it neither is polymorphic nor
/// nests a base (its storage is the plain reference record).
pub(crate) fn class_layout(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
) -> Result<Option<ClassLayout>, crate::EmitError> {
    let polymorphic_set = context.polymorphic_classes();
    let polymorphic = polymorphic_set.contains(&class.name);
    let nested = nested_base(mir, polymorphic_set, class.name);
    // A flat class of a multiple-inheritance hierarchy nests nothing yet
    // implements each polymorphic ancestor's cell trait.
    if !polymorphic
        && nested.is_none()
        && polymorphic_ancestors(mir, polymorphic_set, class.name).is_empty()
    {
        return Ok(None);
    }
    let scoped: HashSet<Symbol> = class.type_params.iter().map(|param| param.name).collect();
    let type_name = |symbol: Symbol| -> Result<String, crate::EmitError> {
        Ok(context.names().type_name(symbol)?.as_str().to_owned())
    };
    let nested_base_type = match nested.and_then(|base| find_class(mir, base)) {
        Some(base) => Some(format!(
            "{}Inner{}",
            type_name(base.name)?,
            ancestor_args_text(mir, context, class.name, base, &scoped)?
        )),
        None => None,
    };
    let own_args = crate::classes::class_type_args_text(mir, context, class)?;
    let mut traits: Vec<(Symbol, bool)> = Vec::new();
    if polymorphic {
        traits.push((class.name, true));
    }
    for ancestor in polymorphic_ancestors(mir, polymorphic_set, class.name) {
        traits.push((ancestor, false));
    }
    let mut cell_impls = Vec::new();
    for (trait_class, own) in traits {
        let Some(trait_mir) = find_class(mir, trait_class) else {
            continue;
        };
        let trait_args = if own {
            own_args.clone()
        } else {
            ancestor_args_text(mir, context, class.name, trait_mir, &scoped)?
        };
        let trait_type = type_name(trait_class)?;
        let mut upcasts = Vec::new();
        for upper in polymorphic_ancestors(mir, polymorphic_set, trait_class) {
            let Some(upper_mir) = find_class(mir, upper) else {
                continue;
            };
            let upper_type = type_name(upper)?;
            upcasts.push(Upcast {
                method: upcast_method_name(&upper_type),
                answers: format!(
                    "::std::rc::Rc<dyn {}{}>",
                    cell_trait_name(&upper_type),
                    ancestor_args_text(mir, context, class.name, upper_mir, &scoped)?
                ),
                value: "self".to_owned(),
            });
        }
        upcasts.extend(view_upcasts(mir, context, (trait_class, class.name))?);
        let field_view = lends_field_view(mir, polymorphic_set, trait_class);
        let fields_impl = if field_view {
            let own_inner = format!("{}Inner{own_args}", type_name(class.name)?);
            Some(fields_impl_text(
                mir,
                context,
                trait_mir,
                &trait_type,
                class,
                &own_inner,
            )?)
        } else {
            None
        };
        cell_impls.push(CellImpl {
            trait_ref: format!("{}{trait_args}", cell_trait_name(&trait_type)),
            inner_view: if field_view {
                format!("dyn {}", fields_trait_name(&trait_type))
            } else {
                format!("{trait_type}Inner{trait_args}")
            },
            cells_view: crate::record_cell::seen_cells_type(mir, context, trait_class)?,
            upcasts,
            closure_check: crate::emitter::weak_receiver::closure_check_impl(
                mir,
                context,
                (trait_class, class.name),
                "::std::cell::RefCell::try_borrow(self)",
            ),
            slot_methods: slot_methods(mir, context, (trait_class, class.name))?,
            fields_impl,
        });
    }
    Ok(Some(ClassLayout {
        polymorphic,
        nested_base_type,
        level_fields: level_fields(mir, polymorphic_set, class),
        cell_impls,
        class_name_literal: crate::class_identity::identity_literal(mir, class.name),
    }))
}

/// The trait declaration of polymorphic `class`: the base view of any cell in
/// its hierarchy, the checked-downcast and class-name probes, the erasure
/// (when the crate erases), and an upcast toward each polymorphic ancestor.
pub(crate) fn cell_trait_declaration(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
    type_params: &str,
    type_args: &str,
    needs_unknown: bool,
) -> Result<String, crate::EmitError> {
    let type_name = context.names().type_name(class.name)?.as_str().to_owned();
    let field_view = lends_field_view(mir, context.polymorphic_classes(), class.name);
    let inner = if field_view {
        format!("dyn {}", fields_trait_name(&type_name))
    } else {
        format!("{type_name}Inner{type_args}")
    };
    let fields_trait = if field_view {
        format!(
            "{}\n",
            fields_trait_declaration(mir, context, class, &type_name)?
        )
    } else {
        String::new()
    };
    let mut methods = vec![
        format!("fn borrow(&self) -> ::std::cell::Ref<'_, {inner}>;"),
        format!("fn borrow_mut(&self) -> ::std::cell::RefMut<'_, {inner}>;"),
        format!(
            "fn try_borrow(&self) -> Result<::std::cell::Ref<'_, {inner}>, ::std::cell::BorrowError>;"
        ),
        "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any>;".to_owned(),
        "fn smelt_class_name(&self) -> &'static str;".to_owned(),
    ];
    methods.extend(
        crate::record_cell::seen_cells_type(mir, context, class.name)?
            .as_deref()
            .map(crate::record_cell::cells_method),
    );
    methods.extend(
        crate::emitter::weak_receiver::closure_check_declaration(mir, context, class.name)
            .as_ref()
            .map(Method::item),
    );
    methods.extend(
        slot_methods(mir, context, (class.name, class.name))?
            .iter()
            .map(|method| format!("{};", method.signature)),
    );
    if needs_unknown {
        methods.push(
            "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown;"
                .to_owned(),
        );
    }
    let scoped: HashSet<Symbol> = class.type_params.iter().map(|param| param.name).collect();
    for upper in polymorphic_ancestors(mir, context.polymorphic_classes(), class.name) {
        let Some(upper_mir) = find_class(mir, upper) else {
            continue;
        };
        let upper_type = context.names().type_name(upper)?.as_str().to_owned();
        methods.push(format!(
            "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}{}>;",
            upcast_method_name(&upper_type),
            cell_trait_name(&upper_type),
            ancestor_args_text(mir, context, class.name, upper_mir, &scoped)?
        ));
    }
    for Upcast {
        method, answers, ..
    } in view_upcasts(mir, context, (class.name, class.name))?
    {
        methods.push(format!(
            "fn {method}(self: ::std::rc::Rc<Self>) -> {answers};"
        ));
    }
    // A widened class's handle may hold a converting view
    // (`crate::class_widening`): its fields are reached through accessors.
    Ok(format!(
        "{fields_trait}/// Any instance of `{type_name}` or of a class extending it, viewed as a `{type_name}`.\n#[allow(dead_code, non_snake_case)]\ntrait {}{type_params} {{ {} }}",
        cell_trait_name(&type_name),
        methods.join(" ")
    ))
}

/// The method of a cell that says which function is the method of the slot `field` (its
/// Rust name).
pub(crate) fn slot_method_name(field: &str) -> String {
    format!("smelt_method_of_{}", field.trim_start_matches("r#"))
}

/// The methods the cell trait of `class` has for the slots a view asks about
/// (`crate::emitter::ViewedMethod::Asked`): each answers the method an instance of
/// `concrete` was built with, its class's own or the one it inherits.
fn slot_methods(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (class, concrete): (Symbol, Symbol),
) -> Result<Vec<Method>, crate::EmitError> {
    let Some(own) = find_class(mir, class).filter(|_| context.is_widened_class(class)) else {
        return Ok(Vec::new());
    };
    crate::classes::own_virtual_slot_names(mir, own)
        .into_iter()
        .filter(|slot| context.strays().replaces_method(*slot))
        .map(|slot| {
            let function = implementing_method(mir, concrete, slot)
                .and_then(|id| mir.functions.get(usize::try_from(id.0).ok()?));
            let identity = match function {
                Some(found) => crate::class_proto::method_identity_expr(mir, found)?,
                None => None,
            };
            let name = slot_method_name(&context.names().field_text(mir, slot));
            Ok(Method::new(
                format!("fn {name}(&self) -> SmeltFunctionIdentity"),
                // An abstract one is no function's.
                identity.map_or_else(
                    || "SmeltFunctionIdentity::default()".to_owned(),
                    RustExpr::into_string,
                ),
            ))
        })
        .collect()
}

/// The conversions the cell trait of polymorphic `class` carries toward the
/// structural view targets its instances are viewed as
/// (`crate::structural_views`): one `smelt_as_<Target>` per target, answering
/// what a handle of the target holds for the same `Rc`, that of the class
/// `concrete`. Every concrete cell of the hierarchy is behind that view.
///
/// A generic target is spelled at the instance `class` is of it. A view source
/// is never generic and its subclasses store the viewed properties at its own
/// types, so every cell of the hierarchy is that same instance.
fn view_upcasts(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    (class, concrete): (Symbol, Symbol),
) -> Result<Vec<Upcast>, crate::EmitError> {
    let mut upcasts = Vec::new();
    for target in context.structural_views().targets(class) {
        let target_type = context.names().type_name(*target)?.as_str().to_owned();
        let args = crate::structural_views::instance_args_text(mir, context, class, *target)?;
        upcasts.push(Upcast {
            method: crate::structural_views::upcast_method_name(&target_type),
            answers: crate::structural_views::held_type_text(context, *target, &args)?,
            value: cases::held_text(context, concrete, *target, "self")?,
        });
    }
    Ok(upcasts)
}

/// One `impl` of a cell trait for `class`'s own concrete cell.
///
/// `handle` is the expression building `class`'s handle from the `Rc` named
/// `self` (`Sub(self)`), and `erase_method` the inherent method that erases
/// that handle as itself (`into_smelt_unknown`, or the own-erasure method of a
/// polymorphic class whose `IntoSmeltUnknown` dispatches back here).
///
/// With `forwards_view` (the own cell of a widened class,
/// `crate::class_widening`) the probes a placeholder cannot answer from its
/// record (the concrete cell, the class name, the erasure, the upcasts)
/// answer through its view slot.
pub(crate) fn cell_impl_text(
    cell_impl: &CellImpl,
    impl_generics: &str,
    cell: &str,
    class_name_literal: &str,
    erase: Option<&str>,
    forwards_view: bool,
) -> String {
    let forward = |call: &str| {
        if forwards_view {
            crate::class_widening::cell_forward(call)
        } else {
            String::new()
        }
    };
    let CellImpl {
        trait_ref,
        inner_view,
        cells_view,
        upcasts,
        closure_check,
        slot_methods,
        fields_impl: _,
    } = cell_impl;
    let mut methods = vec![
        format!(
            "fn borrow(&self) -> ::std::cell::Ref<'_, {inner_view}> {{ ::std::cell::Ref::map(::std::cell::RefCell::borrow(self), |smelt_inner| {{ let smelt_view: &{inner_view} = smelt_inner; smelt_view }}) }}"
        ),
        format!(
            "fn borrow_mut(&self) -> ::std::cell::RefMut<'_, {inner_view}> {{ ::std::cell::RefMut::map(::std::cell::RefCell::borrow_mut(self), |smelt_inner| {{ let smelt_view: &mut {inner_view} = smelt_inner; smelt_view }}) }}"
        ),
        format!(
            "fn try_borrow(&self) -> Result<::std::cell::Ref<'_, {inner_view}>, ::std::cell::BorrowError> {{ ::std::cell::RefCell::try_borrow(self).map(|smelt_guard| ::std::cell::Ref::map(smelt_guard, |smelt_inner| {{ let smelt_view: &{inner_view} = smelt_inner; smelt_view }})) }}"
        ),
        format!(
            "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any> {{ {}self }}",
            forward("smelt_any()")
        ),
        format!(
            "fn smelt_class_name(&self) -> &'static str {{ {}{class_name_literal} }}",
            forward("smelt_class_name()")
                .replace("RefCell::borrow(&self)", "RefCell::borrow(self)")
        ),
    ];
    methods.extend(
        cells_view
            .as_deref()
            .map(crate::record_cell::cells_method_impl),
    );
    methods.extend(closure_check.as_ref().map(Method::item));
    methods.extend(slot_methods.iter().map(Method::item));
    if let Some(erase_call) = erase {
        methods.push(format!(
            "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown {{ {}{erase_call} }}",
            forward("smelt_erase()")
        ));
    }
    for Upcast {
        method,
        answers,
        value,
    } in upcasts
    {
        methods.push(format!(
            "fn {method}(self: ::std::rc::Rc<Self>) -> {answers} {{ {}{value} }}",
            forward(&format!("{method}()"))
        ));
    }
    format!(
        "impl{impl_generics} {trait_ref} for {cell} {{ {} }}",
        methods.join(" ")
    )
}

/// The `Deref`/`DerefMut` impls that let a nested inner record answer its
/// base's fields as its own.
pub(crate) fn deref_impls_text(type_params: &str, inner: &str, base_type: &str) -> String {
    format!(
        "impl{type_params} ::std::ops::Deref for {inner} {{ type Target = {base_type}; fn deref(&self) -> &Self::Target {{ &self.{BASE_FIELD} }} }}\nimpl{type_params} ::std::ops::DerefMut for {inner} {{ fn deref_mut(&mut self) -> &mut Self::Target {{ &mut self.{BASE_FIELD} }} }}"
    )
}

/// The inherent method a polymorphic class erases ITSELF through (its
/// `IntoSmeltUnknown` dispatches to the concrete cell's erasure instead).
pub(crate) const OWN_ERASURE_METHOD: &str = "__smelt_own_into_smelt_unknown";

/// How a descendant class's type arguments follow from an ancestor's, when
/// they do: each of the descendant's parameters (declaration order) is bound
/// from the ancestor argument at `param_sources[k]`, and the ancestor
/// arguments in `fixed` must be the given types (the descendant passed a
/// concrete type there: `class Sub extends Base<string>`).
pub(crate) struct DescendantBinding {
    /// The ancestor parameter position each descendant parameter comes from.
    pub(crate) param_sources: Vec<usize>,
    /// Ancestor positions the descendant fixes to a concrete type.
    pub(crate) fixed: Vec<(usize, smelt_hir::TypeId)>,
}

/// The binding of `descendant`'s type parameters from `ancestor`'s arguments,
/// or `None` when they do not follow (a parameter spelled inside another type,
/// `class Sub<U> extends Base<U[]>`, or one the ancestor never receives): a
/// handle of the ancestor type cannot then name that descendant's type.
pub(crate) fn descendant_binding(
    mir: &Mir,
    descendant: Symbol,
    ancestor: Symbol,
) -> Option<DescendantBinding> {
    let descendant_class = find_class(mir, descendant)?;
    let ancestor_class = find_class(mir, ancestor)?;
    let substitution = crate::classes::inherited_type_substitution(mir, descendant, ancestor);
    let own: Vec<Symbol> = descendant_class
        .type_params
        .iter()
        .map(|param| param.name)
        .collect();
    let mut sources: HashMap<Symbol, usize> = HashMap::new();
    let mut fixed = Vec::new();
    for (index, param) in ancestor_class.type_params.iter().enumerate() {
        let ty = *substitution.get(&param.name)?;
        match mir.types.get(ty) {
            Some(smelt_hir::Type::TypeParam { name }) if own.contains(name) => {
                if sources.insert(*name, index).is_some() {
                    return None;
                }
            }
            _ => {
                let mut mentioned = HashSet::new();
                generic_bindings::collect_type_param_occurrences(mir, ty, &mut mentioned);
                if !mentioned.is_empty() {
                    return None;
                }
                fixed.push((index, ty));
            }
        }
    }
    let param_sources = own
        .iter()
        .map(|name| sources.get(name).copied())
        .collect::<Option<Vec<_>>>()?;
    Some(DescendantBinding {
        param_sources,
        fixed,
    })
}

/// The upcast of the handle `value` of concrete-or-polymorphic class
/// `source` into the polymorphic ancestor `target`'s handle type named
/// `target_type`: the very same `Rc`, unsized (a concrete source) or
/// re-viewed through the source trait's upcast method (a polymorphic one).
pub(crate) fn upcast_handle_expr(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    source: Symbol,
    target: Symbol,
    value: &RustExpr,
) -> Result<String, crate::EmitError> {
    let target_type = context.names().type_name(target)?.as_str().to_owned();
    let cell = cases::held_by(mir, context, source, value);
    Ok(if context.is_polymorphic_class(source) {
        format!(
            "{target_type}({}.{}())",
            cell.tight(),
            upcast_method_name(&target_type)
        )
    } else {
        format!("{target_type}({})", cell.delimited())
    })
}

/// The binder an upcast of a recovered subclass origin reads
/// (`reference_origin`).
pub(crate) const SUBCLASS_ORIGIN_BINDER: &str = "smelt_subclass_origin";

/// A type below another class or view, whose erased instance the upper one
/// takes back as the same object.
#[derive(Debug, Clone)]
pub(crate) struct SubclassOrigin {
    /// The handle type of the lower one.
    pub(crate) handle: String,
    /// The recovered [`SUBCLASS_ORIGIN_BINDER`], as the upper one.
    pub(crate) upcast: String,
    /// Whether that may be another instantiation of the upper one than the one
    /// asked for, which only the running program tells.
    pub(crate) is_checked: bool,
}

/// A class below another one, as the `impl`s of the upper one name its cells.
#[derive(Debug, Clone)]
pub(crate) struct DescendantHandle {
    /// Its generated name.
    pub(crate) name: String,
    /// Its type arguments, as `<A, B>` or nothing.
    pub(crate) args: String,
    /// Whether it is a subclass of the very type that the `impl` is of, rather
    /// than of some instantiation of the upper class.
    pub(crate) is_own: bool,
    /// The types it is named at, where its arguments do not follow from the
    /// parameters of the `impl`.
    pub(crate) given: Vec<smelt_hir::TypeId>,
    /// The types it then gives each parameter of the upper class.
    pub(crate) given_above: Vec<smelt_hir::TypeId>,
}

/// `class` itself, or the class `descendant` below it, as the `impl`s of
/// `class` name them.
///
/// Its type arguments are `class`'s own parameters where they follow from
/// these ([`descendant_binding`]) and need no more than these are bounded by.
/// Otherwise (`class Kennel[D: Dog](Stack[D])`, `class Ints(Stack[int])`,
/// `class Pair[A, B](Stack[A])`) it is each instantiation that the program
/// names.
pub(crate) fn descendant_handles(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
    descendant: Symbol,
) -> Result<Vec<DescendantHandle>, crate::EmitError> {
    let name = context.names().type_name(descendant)?.as_str().to_owned();
    let sources = if descendant == class.name {
        Some((0..class.type_params.len()).collect())
    } else {
        descendant_binding(mir, descendant, class.name)
            .filter(|binding| {
                binding.fixed.is_empty() && !asks_more(mir, context, class, (descendant, binding))
            })
            .map(|binding| binding.param_sources)
    };
    if let Some(positions) = sources {
        let own = own_param_texts(mir, context, class)?;
        let args = positions
            .iter()
            .filter_map(|position: &usize| own.get(*position).cloned())
            .collect::<Vec<_>>();
        let kept = context
            .type_param_elision()
            .retain_carried(descendant, args);
        let listed = if kept.is_empty() {
            String::new()
        } else {
            format!("<{}>", kept.join(", "))
        };
        return Ok(vec![DescendantHandle {
            name,
            args: listed,
            is_own: true,
            given: Vec::new(),
            given_above: Vec::new(),
        }]);
    }
    let is_own = class.type_params.is_empty();
    let instantiations = instantiated_args(mir, context, descendant)?;
    let inherited = crate::classes::inherited_type_substitution(mir, descendant, class.name);
    let own_params = find_class(mir, descendant).map_or(&[][..], |found| &found.type_params);
    let above = |given: &[smelt_hir::TypeId]| {
        let bindings = generic_bindings::CalleeTypeParamBindings::stated(
            own_params
                .iter()
                .map(|param| param.name)
                .zip(given.iter().copied()),
        );
        let types = class
            .type_params
            .iter()
            .filter_map(|param| inherited.get(&param.name).copied());
        types
            .map(|ty| {
                generic_bindings::substituted_type_id_interning(mir, ty, &bindings).unwrap_or(ty)
            })
            .collect()
    };
    Ok(instantiations
        .into_iter()
        .map(|(args, given)| DescendantHandle {
            name: name.clone(),
            args,
            is_own,
            given_above: above(&given),
            given,
        })
        .collect())
}

/// Whether the `impl`s of `descendant` bound a parameter by a trait that those
/// of `class` do not bound the parameter it comes from by.
pub(crate) fn asks_more(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
    (descendant, binding): (Symbol, &DescendantBinding),
) -> bool {
    let stated = |owner, param: &smelt_hir::TypeParamDef| {
        context
            .bound_traits
            .class_param_trait(owner, param.name)
            .map(|planned| &planned.trait_name)
    };
    find_class(mir, descendant).is_some_and(|found| {
        let params = found.type_params.iter().zip(&binding.param_sources);
        params.into_iter().any(|(param, source)| {
            let asked = stated(descendant, param);
            let own = class.type_params.get(*source);
            asked.is_some() && asked != own.and_then(|upper| stated(class.name, upper))
        })
    })
}

/// The type arguments of each instantiation of `class` that the program names,
/// by their text: `<A, B>` or nothing.
fn instantiated_args(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
) -> Result<std::collections::BTreeMap<String, Vec<smelt_hir::TypeId>>, crate::EmitError> {
    let none = HashSet::new();
    let scope = crate::type_substitution::TypeSubstitution::lexical(&none);
    let mut found = std::collections::BTreeMap::new();
    for (id, ty) in (0..).map(smelt_hir::TypeId).zip(mir.types.all()) {
        let smelt_hir::Type::Class { name, args } = ty else {
            continue;
        };
        let mut open = HashSet::new();
        for arg in args {
            generic_bindings::collect_type_param_occurrences(mir, *arg, &mut open);
        }
        if *name != class || !open.is_empty() {
            continue;
        }
        let handle = crate::emitter::FunctionEmitter::rust_type_with_scoped_type_params(
            mir, context, id, &scope,
        )?;
        if !handle.is_inferred() {
            found
                .entry(handle.argument_list())
                .or_insert_with(|| args.clone());
        }
    }
    Ok(found)
}

/// The type parameters of `class` as its own `impl`s list them.
fn own_param_texts(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
) -> Result<Vec<String>, crate::EmitError> {
    class
        .type_params
        .iter()
        .map(|param| {
            let name = mir
                .symbols
                .get(param.name)
                .map(|name| crate::names::type_param(name).into_string())
                .ok_or_else(|| crate::EmitError::new("class type parameter has unknown symbol"))?;
            crate::emitter::record_absence::listed_param(mir, context, class.name, param.name, name)
        })
        .collect()
}

/// The subclass handle types `class`'s `SmeltFromUnknown` takes back as the
/// same object, each with the upcast of the recovered `smelt_subclass_origin`.
///
/// A subclass whose type arguments do not follow from `class`'s own
/// parameters ([`descendant_binding`], or a generic `class` the subclass
/// fixes to a concrete type) cannot be named inside the generic impl; it is
/// rebuilt from the erased snapshot as before. One that bounds a parameter by
/// more than `class` does is named at each type the program gives it.
pub(crate) fn subclass_origins(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
) -> Result<Vec<SubclassOrigin>, crate::EmitError> {
    let own_params = own_param_texts(mir, context, class)?;
    subclass_origins_at(mir, context, class, &own_params, &|_, _| None)
}

/// [`subclass_origins`] for a `class` instantiated at the argument texts
/// `args`; `fixed_matches(index, ty)` says whether a subclass that fixes the
/// argument at `index` to `ty` is an instance of that instantiation, `None`
/// where only the running program knows.
///
/// A subclass that bounds a parameter by more than `class` does is an origin at
/// the types the program gives it: it may not be named at others.
pub(crate) fn subclass_origins_at(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
    args: &[String],
    fixed_matches: &dyn Fn(usize, smelt_hir::TypeId) -> Option<bool>,
) -> Result<Vec<SubclassOrigin>, crate::EmitError> {
    let mut origins = Vec::new();
    for descendant in concrete_classes(mir, context.polymorphic_classes(), class.name) {
        if descendant == class.name {
            continue;
        }
        let Some(binding) = descendant_binding(mir, descendant, class.name) else {
            continue;
        };
        let origin = RustExpr::bound(SUBCLASS_ORIGIN_BINDER);
        let upcast = upcast_handle_expr(mir, context, descendant, class.name, &origin)?;
        if asks_more(mir, context, class, (descendant, &binding)) {
            for found in descendant_handles(mir, context, class, descendant)? {
                let given = found.given_above.iter().enumerate();
                let matches: Vec<_> = given.map(|(index, ty)| fixed_matches(index, *ty)).collect();
                if !matches.contains(&Some(false)) {
                    origins.push(SubclassOrigin {
                        handle: format!("{}{}", found.name, found.args),
                        upcast: upcast.clone(),
                        is_checked: matches.contains(&None),
                    });
                }
            }
            continue;
        }
        if !binding
            .fixed
            .iter()
            .all(|(index, ty)| fixed_matches(*index, *ty) == Some(true))
        {
            continue;
        }
        let Some(bound_args) = binding
            .param_sources
            .iter()
            .map(|index| args.get(*index).cloned())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let descendant_args = context
            .type_param_elision()
            .retain_carried(descendant, bound_args);
        let descendant_type = context.names().type_name(descendant)?.as_str().to_owned();
        let handle = if descendant_args.is_empty() {
            descendant_type
        } else {
            format!("{descendant_type}<{}>", descendant_args.join(", "))
        };
        origins.push(SubclassOrigin {
            handle,
            upcast,
            is_checked: false,
        });
    }
    Ok(origins)
}

/// The inner-record literal of reference class `class` from its flat field
/// initializers `parts` (`"name: value"`, in any order, as every record
/// literal of the emitter builds them).
///
/// A class that nests its base (`crate::class_polymorphism`) distributes the
/// parts over its levels: each base level's own fields (and its phantom, when
/// it declares one) go into that level's record, and the record of each
/// level is the [`BASE_FIELD`] of the one below it. Any other class's literal
/// is the flat `NameInner { .. }` it always was.
pub(crate) fn inner_literal(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
    parts: &[String],
) -> Result<String, crate::EmitError> {
    let type_name = |symbol: Symbol| -> Result<String, crate::EmitError> {
        Ok(context.names().type_name(symbol)?.as_str().to_owned())
    };
    let polymorphic = context.polymorphic_classes();
    // A widened level's record holds its view slot, empty on every record a
    // literal builds (`crate::class_widening`).
    let slot_part = format!("{}: None", crate::class_widening::VIEW_SLOT_FIELD);
    if nested_base(mir, polymorphic, class).is_none() {
        let mut flat_parts = parts.to_vec();
        if context.is_widened_class(class) {
            flat_parts.push(slot_part);
        }
        let name = type_name(class)?;
        let inner = |rest: Vec<String>| format!("{name}Inner {{ {} }}", rest.join(", "));
        return Ok(crate::record_cell::literal(
            mir,
            context,
            &[(class, name.clone())],
            &flat_parts,
            inner,
        ));
    }
    // Levels from the class itself up to the topmost nested base.
    let mut levels = vec![class];
    let mut seen = HashSet::from([class]);
    while let Some(base) = levels
        .last()
        .and_then(|last| nested_base(mir, polymorphic, *last))
    {
        if !seen.insert(base) {
            break;
        }
        levels.push(base);
    }
    let part_name = |part: &str| part.split(':').next().unwrap_or("").trim().to_owned();
    let mut level_parts: Vec<Vec<String>> = vec![Vec::new(); levels.len()];
    let mut owner_of: HashMap<String, usize> = HashMap::new();
    for (index, level) in levels.iter().enumerate() {
        let Some(level_class) = find_class(mir, *level) else {
            continue;
        };
        for field in level_fields(mir, polymorphic, level_class) {
            owner_of.insert(context.names().field_text(mir, field.name), index);
        }
        if index > 0
            && context
                .type_param_elision()
                .emits_phantom(level_class.name, level_class.type_params.len())
            && let Some(bucket) = level_parts.get_mut(index)
        {
            bucket.push("_smelt_phantom: ::std::marker::PhantomData".to_owned());
        }
        if context.is_widened_class(level_class.name)
            && let Some(bucket) = level_parts.get_mut(index)
        {
            bucket.push(slot_part.clone());
        }
    }
    let named_levels = levels
        .into_iter()
        .map(|level| Ok((level, type_name(level)?)))
        .collect::<Result<Vec<_>, crate::EmitError>>()?;
    let inner = |rest: Vec<String>| {
        for part in rest {
            let index = owner_of.get(&part_name(&part)).copied().unwrap_or(0);
            if let Some(bucket) = level_parts.get_mut(index) {
                bucket.push(part);
            }
        }
        let mut literal = String::new();
        for ((_, name), own) in named_levels.iter().zip(level_parts).rev() {
            let mut fields = Vec::new();
            if !literal.is_empty() {
                fields.push(format!("{BASE_FIELD}: {literal}"));
            }
            fields.extend(own);
            literal = format!("{name}Inner {{ {} }}", fields.join(", "));
        }
        literal
    };
    Ok(crate::record_cell::literal(
        mir,
        context,
        &named_levels,
        parts,
        inner,
    ))
}

/// The inherent method holding a polymorphic class's generated field
/// projection, which [`OWN_ERASURE_METHOD`] falls back to when no emitter can
/// render the inline projection.
pub(crate) const PROJECTED_ERASURE_METHOD: &str = "__smelt_project_into_smelt_unknown";

/// The [`OWN_ERASURE_METHOD`] of `class`, rendered by a function emitter
/// hosted on one of the class's own functions (any works: only the class's
/// type parameters must be in scope).
pub(crate) fn own_erasure_method(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
) -> Result<String, crate::EmitError> {
    let fallback = if context.is_polymorphic_class(class.name) {
        format!("smelt_own.{PROJECTED_ERASURE_METHOD}()")
    } else {
        "IntoSmeltUnknown::into_smelt_unknown(smelt_own)".to_owned()
    };
    let candidate = class
        .constructor
        .into_iter()
        .chain(crate::classes::effective_class_methods(mir, class))
        .find_map(|function| mir.functions.get(usize::try_from(function.0).ok()?));
    // A generic class erases through its generated projection: the inline
    // projection renders each callable slot's erased adapter, whose
    // by-reference `&T` parameters it cannot spell for a class parameter.
    let Some(host) = candidate.filter(|_| class.type_params.is_empty()) else {
        return Ok(format!(
            "    #[allow(dead_code)]\n    fn {OWN_ERASURE_METHOD}(self) -> SmeltUnknown {{ let smelt_own = self; {fallback} }}\n"
        ));
    };
    // The class at its own parameters, as the host function's locals spell it.
    let class_ty = host
        .locals
        .iter()
        .map(|local| local.ty)
        .chain(std::iter::once(host.return_ty))
        .find(|ty| match mir.types.get(*ty) {
            Some(smelt_hir::Type::Class { name, args }) if *name == class.name => {
                args.len() == class.type_params.len()
                    && args.iter().zip(&class.type_params).all(|(arg, param)| {
                        matches!(
                            mir.types.get(*arg),
                            Some(smelt_hir::Type::TypeParam { name: arg_param }) if *arg_param == param.name
                        )
                    })
            }
            _ => false,
        });
    let emitter = crate::emitter::FunctionEmitter::new(mir, context, host)?;
    emitter.own_erasure_method_text(class_ty, &fallback)
}

/// The function implementing the method named `method` for instances of
/// `class`: its own declaration, else the first ancestor's along its MRO.
pub(crate) fn implementing_method(
    mir: &Mir,
    class: Symbol,
    method: Symbol,
) -> Option<smelt_mir::FuncId> {
    // The first class of the MRO declaring it (the nearest ancestor under
    // single inheritance).
    for name in mir.class_mro(class) {
        let found = find_class(mir, name)?;
        for id in &found.methods {
            let function = mir.functions.get(usize::try_from(id.0).ok()?)?;
            if matches!(function.origin, smelt_mir::HirOrigin::ClassMethod { method: own, .. } if own == method)
            {
                return Some(*id);
            }
        }
    }
    None
}

/// Whether the method `method` of the polymorphic class `class` is
/// overridden by some instance class below it, so the class's own method
/// forwards to that override (`FunctionEmitter::override_dispatch_prologue`).
///
/// A class prototype's method (`Animal.prototype.speak.call(dog)`) runs the
/// class's own body whatever the receiver is, so such a method gets a copy
/// that does not forward, named by [`crate::classes::super_copy_name`] (the
/// copy a `super` call reaches is the same body).
pub(crate) fn method_overridden_below(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
    method: Symbol,
) -> bool {
    if !polymorphic.contains(&class) {
        return false;
    }
    let own = implementing_method(mir, class, method);
    concrete_classes(mir, polymorphic, class)
        .into_iter()
        .filter(|concrete| *concrete != class)
        .any(|concrete| implementing_method(mir, concrete, method) != own)
}

/// The ancestor level of a nested layout that stores `field` of `class`,
/// when it is not `class`'s own level (see [`level_fields`]).
pub(crate) fn storing_level(
    mir: &Mir,
    polymorphic: &HashSet<Symbol>,
    class: Symbol,
    field: Symbol,
) -> Option<Symbol> {
    // A class that nests no base stores every field itself, or the field is
    // nowhere: either way no ancestor level stores it. Answered before
    // deriving the class's layout, which every field access asks (#571).
    nested_base(mir, polymorphic, class)?;
    let stores = |level: Symbol| {
        find_class(mir, level).is_some_and(|found| {
            level_fields(mir, polymorphic, found)
                .iter()
                .any(|candidate| candidate.name == field)
        })
    };
    if stores(class) {
        return None;
    }
    let mut level = class;
    let mut seen = HashSet::from([class]);
    while let Some(base) = nested_base(mir, polymorphic, level) {
        if !seen.insert(base) {
            return None;
        }
        if stores(base) {
            return Some(base);
        }
        level = base;
    }
    None
}

/// The type a nested layout stores `field` of `class` at, when a nested
/// ancestor level stores it at another type than `class`'s own redeclared
/// one (`class Dog extends Animal { declare food: string }`); `None` when
/// the field is stored at `class`'s own type.
///
/// The stored type is the storing level's declaration read at `class`'s base
/// arguments, so a callable slot that only differs by its parameters' ABI
/// (`Fn(&T)` against `Fn(f64)`) is not a redeclaration. A union over the
/// parameters of that level which has no enum (`T | number` beside a subclass at
/// `number`, `crate::union_instances`) is erased in it at every argument, while
/// the union of the arguments may well have an enum of its own.
pub(crate) fn redeclared_field_storage(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
    field: Symbol,
) -> Option<smelt_hir::TypeId> {
    let storing = storing_level(mir, context.polymorphic_classes(), class, field)?;
    let own_ty = effective_class_fields(mir, find_class(mir, class)?)
        .into_iter()
        .find(|candidate| candidate.name == field)?
        .ty;
    let declared = effective_class_fields(mir, find_class(mir, storing)?)
        .into_iter()
        .find(|candidate| candidate.name == field)?
        .ty;
    let substitution = crate::classes::inherited_type_substitution(mir, class, storing);
    let stored = generic_bindings::substitute_existing_type(
        mir,
        with_erased_unions(mir, context, declared),
        &substitution,
    );
    (stored != own_ty).then_some(stored)
}

/// `declared` as the generic record that declares it stores it: a union over type
/// parameters without an enum is `unknown`, also as the values of a dictionary.
///
/// A list of such a union is stored erased as well, but no list reads another as
/// the one object it is, so it stays as declared here.
fn with_erased_unions(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    declared: smelt_hir::TypeId,
) -> smelt_hir::TypeId {
    use smelt_hir::Type;
    match mir.types.get(declared) {
        Some(Type::Union(_))
            if crate::deep_equality::mentions_type_param(mir, declared, 0)
                && !context.is_stored_union(mir, declared) =>
        {
            mir.types.intern_late(Type::Unknown)
        }
        Some(Type::Dict(key, value))
            if smelt_mir::record_storage::is_named_key(&mir.types, *key) =>
        {
            let stored = with_erased_unions(mir, context, *value);
            if stored == *value {
                declared
            } else {
                mir.types.intern_late(Type::Dict(*key, stored))
            }
        }
        _ => declared,
    }
}

/// The type the generic record `record`, a class or an interface, stores its own
/// dictionary `field` at when that is not its type at `args`, by
/// [`with_erased_unions`].
pub(crate) fn erased_dictionary_storage(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    record: Symbol,
    args: &[smelt_hir::TypeId],
    field: Symbol,
) -> Option<smelt_hir::TypeId> {
    let (params, fields) = if let Some(class) = find_class(mir, record) {
        (&class.type_params, effective_class_fields(mir, class))
    } else {
        let interface = mir.interface_named(record)?;
        (
            &interface.type_params,
            crate::classes::effective_interface_fields(mir, interface),
        )
    };
    if params.is_empty() || params.len() != args.len() {
        return None;
    }
    let declared = fields.into_iter().find(|own| own.name == field)?.ty;
    let stored = with_erased_unions(mir, context, declared);
    if stored == declared || !matches!(mir.types.get(declared), Some(smelt_hir::Type::Dict(..))) {
        return None;
    }
    let arguments = params
        .iter()
        .map(|param| param.name)
        .zip(args.iter().copied());
    let own = generic_bindings::substitute_existing_type(mir, declared, &arguments.collect());
    (with_erased_unions(mir, context, own) != stored).then_some(stored)
}

/// The roots of the class hierarchies whose runtime class name the program
/// reads: an `instanceof`/`isinstance` test names one of their classes, an `in` asks for
/// a key that only a subclass has, a write through an interface can be refused by a
/// getter a subclass overrides, or a change of an instance by its integrity level, and
/// the error names its class. Only those handles get [`class_name_method`].
pub(crate) fn class_name_hierarchies(mir: &Mir) -> HashSet<Symbol> {
    let mut roots = HashSet::new();
    let mut read = |class| roots.insert(crate::class_identity::hierarchy_root(mir, class));
    for value in crate::stdlib::rvalues(mir) {
        if let smelt_mir::Rvalue::InstanceOf { class, .. } = value {
            read(*class);
        }
    }
    for class in classes_asked_for_subclass_members(mir) {
        read(class);
    }
    for ty in crate::place_types::guarded_types(mir) {
        if let Some(&smelt_hir::Type::Class { name, .. }) = mir.types.get(ty) {
            read(name);
        }
    }
    crate::class_getter_slots::for_each_refusing_hierarchy(mir, |class| {
        read(class);
    });
    roots
}

/// The classes an instance of which is asked for a key that only subclasses have
/// (`"y" in point`): the answer is the instance's class.
pub(crate) fn classes_asked_for_subclass_members(mir: &Mir) -> HashSet<Symbol> {
    let mut found = HashSet::new();
    for body in mir.bodies() {
        for value in body.blocks.iter().flat_map(smelt_mir::BasicBlock::values) {
            if let smelt_mir::Rvalue::DictContainsKey { dict, key, .. } = value
                && let smelt_mir::Operand::Const(smelt_mir::Constant::String(member)) = key
                && let Some(ty) = crate::place_types::operand_ty(mir, body.locals, dict)
                && let Some(&smelt_hir::Type::Class { name, .. }) = mir.types.get(ty)
                && !crate::classes::subclasses_with(mir, name, member).is_empty()
            {
                found.insert(name);
            }
        }
    }
    found
}

/// The inherent `smelt_class_name` method of a handle of a polymorphic
/// hierarchy: the constructed class's source name, which `instanceof` and
/// Python's `isinstance`/`type(x).__name__` compare.
///
/// A polymorphic handle asks its trait object. A leaf's cell implements the
/// cell trait of every polymorphic ancestor, so `leaf.0.smelt_class_name()`
/// is ambiguous (E0034) once the hierarchy is three levels deep; its method
/// asks the nearest ancestor's trait by path. `None` for a class outside any
/// polymorphic hierarchy, or one whose hierarchy no test reads
/// (`class_name_hierarchies`).
pub(crate) fn class_name_method(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    read_roots: &HashSet<Symbol>,
    class: Symbol,
) -> Result<Option<String>, crate::EmitError> {
    // A multiple-inheritance hierarchy has no single root: a test against any
    // of its classes may read any of its handles.
    if !read_roots.contains(&crate::class_identity::hierarchy_root(mir, class))
        && !mir.in_multiple_inheritance_hierarchy(class)
    {
        return Ok(None);
    }
    let body = if context.is_polymorphic_class(class) {
        "self.0.smelt_class_name()".to_owned()
    } else {
        let Some(ancestor) = polymorphic_ancestors(mir, context.polymorphic_classes(), class)
            .first()
            .copied()
        else {
            return Ok(None);
        };
        let ancestor_name = context.names().type_name(ancestor)?;
        format!(
            "{}::smelt_class_name(&*self.0)",
            cell_trait_name(ancestor_name.as_str())
        )
    };
    Ok(Some(format!(
        "    #[allow(dead_code)]\n    fn smelt_class_name(&self) -> &'static str {{ {body} }}\n"
    )))
}
