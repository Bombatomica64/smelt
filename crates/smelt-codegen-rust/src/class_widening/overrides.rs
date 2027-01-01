//! How a view reaches the methods of a subclass.
//!
//! ```ts
//! class Loud<V> extends Holder<V> { set(value: V) { this.last = value; super.set(value); } }
//! const wide: Holder<unknown> = new Loud<number>(1);
//! wide.set("free");
//! ```
//!
//! The object is a `Loud`, so its `set` runs, with a text. `wide` is a view of a
//! `Holder<number>`, and only what is behind it knows of which class that is: the view
//! hands the object as a `Loud<unknown>` ([`OWN_CLASS`]), a view too, and the override
//! runs on that one.
//!
//! A subclass that fixes the type (`class Count extends Holder<number>`) is of one type
//! only. The view hands the object as it is, and each argument is converted to what the
//! override takes, as it is for any function that is given a value of no known type.

use std::collections::HashSet;

use smelt_hir::Symbol;
use smelt_mir::{Mir, MirClass};

use super::{source_side, viewable_types};
use crate::EmitError;
use crate::class_polymorphism::{
    asks_more, concrete_classes, descendant_binding, implementing_method, polymorphic_ancestors,
};
use crate::classes::find_class;
use crate::emitter::{EmitContext, FunctionEmitter};
use crate::type_substitution::TypeSubstitution;

/// The method of a view that gives the object behind it as a handle of its own class, at
/// the type arguments of the view.
pub(crate) const OWN_CLASS: &str = "smelt_at_own_class";

/// A subclass whose type arguments follow from those of the widened class above it.
pub(crate) struct Subclass {
    /// Its symbol.
    pub(crate) class: Symbol,
    /// Its Rust name.
    name: String,
    /// The position, among the type arguments the class above carries, of each it carries.
    sources: Vec<usize>,
}

impl Subclass {
    /// The subclass `below` of `class`, if a view of `class` can hand its object as one.
    fn of(
        mir: &Mir,
        context: &EmitContext,
        class: &MirClass,
        below: Symbol,
    ) -> Result<Option<Self>, EmitError> {
        handed_as(mir, context, class, below)
            .map(|sources| {
                Ok(Self {
                    class: below,
                    name: context.names().type_name(below)?.as_str().to_owned(),
                    sources,
                })
            })
            .transpose()
    }

    /// Its type at the type arguments `args` of the class above.
    pub(crate) fn at(&self, args: &[String]) -> String {
        let own: Vec<&str> = self
            .sources
            .iter()
            .filter_map(|index| args.get(*index).map(String::as_str))
            .collect();
        format!("{}<{}>", self.name, own.join(", "))
    }
}

/// The position, among the type arguments its ancestor `class` carries, of each that
/// `below` carries, if a view of `class` can hand its object as one: `below` is widened
/// too, and fixes no type argument (as `Count extends Holder<number>` does).
fn handed_as(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    below: Symbol,
) -> Option<Vec<usize>> {
    let binding = descendant_binding(mir, below, class.name).filter(|found| {
        found.fixed.is_empty()
            && context.is_widened_class(below)
            && !asks_more(mir, context, class, (below, found))
    })?;
    let elision = context.type_param_elision();
    let above = elision.retain_carried(class.name, (0..class.type_params.len()).collect());
    elision
        .retain_carried(below, binding.param_sources)
        .into_iter()
        .map(|source| above.iter().position(|index| *index == source))
        .collect()
}

/// The subclasses of `class` that a view of it hands its object as. `None` where a view
/// does not tell the class of its object ([`OWN_CLASS`]): the program writes no value
/// through one that the object's own type does not have, or no override can be reached.
pub(crate) fn subclasses(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
) -> Result<Option<Vec<Subclass>>, EmitError> {
    let Some(own) = find_class(mir, class)
        .filter(|_| context.strays().writes_through_instances() && context.is_widened_class(class))
    else {
        return Ok(None);
    };
    let mut handed = Vec::new();
    let mut tells = false;
    for below in concrete_classes(mir, context.polymorphic_classes(), class) {
        if below == class {
            continue;
        }
        handed.extend(Subclass::of(mir, context, own, below)?);
        tells |= is_of_one_type(mir, context, own, below);
    }
    Ok((tells || !handed.is_empty()).then_some(handed))
}

/// Whether `below` is a subclass of `class` of one type only, which fixes every type
/// argument of `class` it has: a view of `class` hands its object as it is.
pub(crate) fn is_of_one_type(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    below: Symbol,
) -> bool {
    find_class(mir, below).is_some_and(|own| own.type_params.is_empty())
        && descendant_binding(mir, below, class.name)
            .is_some_and(|found| !asks_more(mir, context, class, (below, &found)))
}

/// Whether a view of `class` reaches every override of its method `method`.
pub(crate) fn reaches_overrides(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    method: Symbol,
) -> bool {
    let own = implementing_method(mir, class, method);
    let Some(above) = find_class(mir, class) else {
        return false;
    };
    concrete_classes(mir, context.polymorphic_classes(), class)
        .into_iter()
        .filter(|below| *below != class && implementing_method(mir, *below, method) != own)
        .all(|below| {
            handed_as(mir, context, above, below).is_some()
                || is_of_one_type(mir, context, above, below)
        })
}

/// The declaration and the body of [`OWN_CLASS`] in the view of a class with the
/// type parameters `idents`, whose subclasses are `below`.
pub(super) fn own_class_text(idents: &[String], below: &[Subclass]) -> (String, String) {
    let signature = format!("fn {OWN_CLASS}(&self) -> ::std::rc::Rc<dyn ::std::any::Any>");
    let (mut handed, mut held) = (String::new(), String::new());
    for subclass in below {
        let wide = subclass.at(idents);
        let source = source_side(&wide, idents);
        let name = &subclass.name;
        let [seen, made] = [&wide, &source].map(|handle| handle.replacen('<', "::<", 1));
        handed.push_str(&format!(
            "if let Some(smelt_handle) = smelt_own.downcast_ref::<{source}>() {{ return ::std::rc::Rc::new({seen}::smelt_retarget(smelt_handle.clone())); }} "
        ));
        held.push_str(&format!(
            "let smelt_any = match smelt_any.downcast::<{}>() {{ Ok(smelt_cell) => return ::std::rc::Rc::new({seen}::smelt_retarget({made}(smelt_cell))), Err(smelt_other) => smelt_other }}; ",
            crate::record_cell::cell_type(name, source.strip_prefix(name.as_str()).unwrap_or_default())
        ));
    }
    let body = format!(
        "{signature} {{ if let Some(smelt_view) = self.source.smelt_view() {{ let smelt_own = smelt_view.{OWN_CLASS}(); {handed}return smelt_own; }} let smelt_any = ::std::rc::Rc::clone(&self.source.0).smelt_any(); {held}smelt_any }}"
    );
    (format!("{signature};"), body)
}

/// The instantiations of `class` that a view of a class above it hands its object at.
pub(super) fn handed_instantiations(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
) -> Result<Vec<String>, EmitError> {
    let none = HashSet::new();
    let mut handles = Vec::new();
    for above in polymorphic_ancestors(mir, context.polymorphic_classes(), class) {
        let Some(own) = subclasses(mir, context, above)?
            .into_iter()
            .flatten()
            .find(|it| it.class == class)
        else {
            continue;
        };
        for (_, args) in viewable_types(mir, context, above) {
            let rendered = args
                .into_iter()
                .map(|arg| {
                    FunctionEmitter::rust_type_with_scoped_type_params(
                        mir,
                        context,
                        arg,
                        &TypeSubstitution::lexical(&none),
                    )
                    .map(crate::rust::RustType::into_string)
                })
                .collect::<Result<Vec<_>, _>>()?;
            handles.push(own.at(&rendered));
        }
    }
    Ok(handles)
}
