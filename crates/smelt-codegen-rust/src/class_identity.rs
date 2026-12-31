//! Runtime class identity: which generated classes carry the hidden
//! `_smelt_class` tag naming the class an instance was constructed as.
//!
//! # The tag of a class
//!
//! A class is its declaration: two modules, or two blocks of a namespace, may
//! each declare a class `Order`, and an instance of one is none of the other.
//! [`class_tag`] is what stands for the class at run time, everywhere: in the
//! marker of an erased instance, in what `instanceof` compares, and as the key
//! of the class's prototype, its value and its constructor. It is the class's
//! name when no other class of the program has that name, nor a built-in exception. Otherwise it is the
//! name, a separator and the name the crate declares the class by, and the
//! runtime cuts it at the separator where it prints the name
//! (`smelt_class_display_name`).
//!
//! # The hidden field
//!
//! Smelt flattens inheritance: a subclass is its own struct carrying its base's
//! fields first (`classes::effective_class_fields`), and a value whose static
//! type is the base is the BASE struct. Passing a `Sub` where a `Base` is
//! expected (`function f(): Base { return new Sub(); }`, an element of a
//! `Base[]`) therefore converts it field-wise into a `Base`
//! (`emitter::coercion::record_adapter`). That conversion used to lose which
//! class the instance was constructed as, so `f() instanceof Sub` folded to
//! `false` from the static type alone, where JavaScript answers `true`: an
//! object's class is a property of the object, not of the slot holding it.
//!
//! The tag is that property. It is an `&'static str` field holding the tag
//! of the class whose constructor allocated the instance:
//!
//! - every struct literal that ALLOCATES an instance (a constructor's `this`)
//!   writes its own class's name;
//! - every conversion between two classes of one hierarchy copies the source's
//!   tag, so an upcast keeps the constructed class;
//! - an erasure stamps the tag as the `__smelt_class` marker, and narrowing an
//!   erased value back restores it from that marker;
//! - `value instanceof Sub` on a value statically typed as a strict ancestor of
//!   `Sub` compares the tag with `Sub` and its descendants
//!   (`emitter::instance_of`).
//!
//! Pay-for-use: a class carries the tag only when the program asks an instance
//! of its hierarchy for its class through a slot that may hold a subclass:
//!
//! - an `instanceof` whose target has a program base class;
//! - a print or a `constructor` read ([`crate::class_observation`]) of a value
//!   typed as a class some subclass instance is stored at
//!   ([`crate::class_upcasts`]).
//!
//! A program that does neither, or whose subclasses never reach a slot of an
//! ancestor, has no tag.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the identity helpers are shared by the struct emitters and the function emitter"
)]

use std::collections::HashSet;
use std::fmt::Write as _;

use smelt_hir::Symbol;
use smelt_mir::{Mir, MirClass, Rvalue, Statement};
use smelt_stdlib::runtime_symbols::markers::CLASS_TAG_SEPARATOR;

use crate::class_observation::ObservedClasses;
use crate::classes::find_class;

/// The Rust name of the hidden identity field.
///
/// Not a source identifier a class can declare (`_smelt` names are reserved
/// for generated members, see `names::escape`), and never an own property: no
/// enumeration, JSON or inspection view lists it.
pub(crate) const CLASS_IDENTITY_FIELD: &str = "_smelt_class";

/// The root of `class`'s hierarchy inside the program: the topmost ancestor
/// that is a generated class (a builtin base such as `Error` ends the walk).
pub(crate) fn hierarchy_root(mir: &Mir, class: Symbol) -> Symbol {
    let mut current = class;
    let mut seen = HashSet::from([class]);
    while let Some(base) = find_class(mir, current).and_then(|found| found.base) {
        if find_class(mir, base).is_none() || !seen.insert(base) {
            break;
        }
        current = base;
    }
    current
}

/// Whether `class` is an instance class of the program (a statics frame is
/// the class VALUE of a per-evaluation class, never an instance a hierarchy
/// check meets).
fn is_instance_class(class: &MirClass) -> bool {
    class.statics_of.is_none()
}

/// The classes whose instances carry the identity tag.
///
/// A class carries it when its hierarchy (all classes sharing its program
/// root) contains an `instanceof` target that extends another generated
/// class, a class asked for a key of a subclass, or one observed otherwise while it may hold a subclass: only
/// then can the answer differ from the static type's.
pub(crate) fn identity_classes(mir: &Mir) -> HashSet<Symbol> {
    let mut roots = tested_roots(mir);
    roots.extend(observed_roots(mir));
    if roots.is_empty() {
        return HashSet::new();
    }
    mir.classes
        .iter()
        .filter(|class| is_instance_class(class))
        .filter(|class| roots.contains(&hierarchy_root(mir, class.name)))
        .map(|class| class.name)
        .collect()
}

/// The hierarchies of the classes the program observes otherwise than by
/// `instanceof`, at a slot a subclass instance reaches.
fn observed_roots(mir: &Mir) -> HashSet<Symbol> {
    let stored = crate::class_upcasts::stored(mir);
    if stored.upcasts.is_empty() {
        return HashSet::new();
    }
    let observed = ObservedClasses::of(mir, &stored);
    stored
        .upcasts
        .into_iter()
        .map(|(_, ancestor)| ancestor)
        .filter(|ancestor| mir.has_class(*ancestor) && observed.holds(*ancestor))
        .map(|ancestor| hierarchy_root(mir, ancestor))
        .collect()
}

/// The hierarchies of the `instanceof` targets that extend a generated class, and of the
/// classes whose instances are asked for a key only a subclass has (`"near" in token`).
fn tested_roots(mir: &Mir) -> HashSet<Symbol> {
    let mut roots: HashSet<Symbol> =
        crate::class_polymorphism::classes_asked_for_subclass_members(mir)
            .into_iter()
            .map(|class| hierarchy_root(mir, class))
            .collect();
    let bodies = mir
        .functions
        .iter()
        .map(|function| &function.blocks)
        .chain(mir.closures.iter().map(|closure| &closure.blocks));
    for blocks in bodies {
        for block in blocks {
            for statement in &block.statements {
                let Statement::Assign {
                    value: Rvalue::InstanceOf { class, .. },
                    ..
                } = statement
                else {
                    continue;
                };
                let Some(target) = find_class(mir, *class) else {
                    continue;
                };
                if is_instance_class(target)
                    && target
                        .base
                        .is_some_and(|base| find_class(mir, base).is_some())
                {
                    roots.insert(hierarchy_root(mir, *class));
                }
            }
        }
    }
    roots
}

/// The name `class` has in its source.
pub(crate) fn class_name(mir: &Mir, class: Symbol) -> &str {
    mir.names
        .get(class)
        .or_else(|| mir.symbols.get(class))
        .unwrap_or("class")
}

/// Python's `__name__` of `class`: a nested class is named without the classes
/// around it (`Inner`, where its `__qualname__` is `Outer.Inner`).
pub(crate) fn python_class_name(mir: &Mir, class: Symbol) -> &str {
    let name = class_name(mir, class);
    name.rsplit('.').next().unwrap_or(name)
}

/// Whether an exception class of the program is nested in another class, so
/// that its `__name__` is not its whole name.
pub(crate) fn nests_an_exception(mir: &Mir) -> bool {
    mir.classes.iter().any(|class| {
        class
            .protocols
            .iter()
            .any(|protocol| matches!(protocol, smelt_mir::MirClassProtocol::PyException { .. }))
            && class_name(mir, class.name).contains('.')
    })
}

/// Whether `class` is declared by another name because Python has a built-in
/// exception of the name it has. An `except` compares both with one list.
fn has_exception_name(mir: &Mir, class: Symbol) -> bool {
    let name = class_name(mir, class);
    mir.symbols.get(class) != Some(name)
        && smelt_stdlib::py_exceptions::builtin_exception_chain(name).is_some()
}

/// Whether another class of the program, or a built-in exception, has the name
/// of `class`.
fn shares_name(mir: &Mir, class: Symbol) -> bool {
    let name = class_name(mir, class);
    has_exception_name(mir, class)
        || mir.classes.iter().any(|other| {
            other.name != class && is_instance_class(other) && class_name(mir, other.name) == name
        })
}

/// What the tags of a program are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagForm {
    /// The names of its classes.
    Name,
    /// Names, some followed by a declaration, which printing cuts.
    Declaration,
}

/// The form of the tags of the program: [`TagForm::Name`] unless two classes
/// have one name ([`shares_name`]).
pub(crate) fn tag_form(mir: &Mir) -> TagForm {
    let mut names = HashSet::new();
    let is_shared = mir
        .classes
        .iter()
        .filter(|class| is_instance_class(class))
        .any(|class| {
            !names.insert(class_name(mir, class.name)) || has_exception_name(mir, class.name)
        });
    if is_shared {
        TagForm::Declaration
    } else {
        TagForm::Name
    }
}

/// What stands for `class` at run time; see the module docs.
pub(crate) fn class_tag(mir: &Mir, class: Symbol) -> String {
    let name = class_name(mir, class);
    match mir.symbols.get(class) {
        Some(declared) if declared != name && shares_name(mir, class) => {
            format!("{name}{CLASS_TAG_SEPARATOR}{declared}")
        }
        _ => name.to_owned(),
    }
}

/// The Rust string literal of the tag of `class`.
pub(crate) fn identity_literal(mir: &Mir, class: Symbol) -> String {
    format!("{:?}", class_tag(mir, class))
}

/// The tags of an instance that is `target` or one of
/// its descendants: the set `value instanceof target` accepts.
pub(crate) fn identity_literals_extending(mir: &Mir, target: Symbol) -> Vec<String> {
    let mut literals = Vec::new();
    for class in &mir.classes {
        if !is_instance_class(class) {
            continue;
        }
        // Along the MRO: with several bases a class extends each of them.
        if mir.class_mro(class.name).contains(&target) {
            let literal = identity_literal(mir, class.name);
            if !literals.contains(&literal) {
                literals.push(literal);
            }
        }
    }
    literals
}

/// The struct field line declaring the tag. A class that also derives serde
/// skips it: the tag is not an own property, so `JSON.stringify` never sees
/// it, and a decoded instance takes its class's own name from `Default`.
pub(crate) fn field_declaration(serde: bool) -> String {
    let skip = if serde { "#[serde(skip)] " } else { "" };
    format!("{skip}{CLASS_IDENTITY_FIELD}: &'static str,")
}

/// The tag of an instance of `class` rebuilt from an erased object, whose
/// `__smelt_class` marker (`marker`, an `Option<SmeltUnknown>` expression)
/// names the class it was constructed as: that class when it is `class` or a
/// descendant, otherwise `class` itself (a plain object narrowed to the class).
pub(crate) fn identity_from_marker_expr(mir: &Mir, class: Symbol, marker: &str) -> String {
    let own = identity_literal(mir, class);
    let mut arms = String::new();
    for literal in identity_literals_extending(mir, class) {
        if literal != own {
            let _ = write!(
                arms,
                "Some(SmeltUnknown::String(smelt_class_name)) if smelt_class_name.eq_str({literal}) => {literal}, "
            );
        }
    }
    if arms.is_empty() {
        return own;
    }
    format!("match {marker} {{ {arms}_ => {own} }}")
}
