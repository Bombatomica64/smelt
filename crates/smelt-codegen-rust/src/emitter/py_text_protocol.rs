//! A Python class's text: `SmeltPyRepr` impls for classes that define
//! `__repr__` (and optionally `__str__`), and for those that leave it to
//! `object`.
//!
//! `repr(x)`, `str(x)` and `print(x)` of a class instance call its method
//! directly (the frontend lowers them to the method call). A class instance
//! INSIDE a printed container (`print([x])`, `repr((x, 1))`) is written by the
//! container's `SmeltPyRepr` impl, which asks each element for its `repr`; this
//! module gives such a class the impl, delegating to its own methods:
//!
//! * `py_repr` calls `__repr__`;
//! * `py_str` calls `__str__`, or `__repr__` when the class has no `__str__`
//!   (`object.__str__` is `repr`).
//!
//! A class with no `__repr__` is written as `object` writes it, by its class and
//! its identity: `<app.C object at 0x7f3c5a1b2d90>`. Only the classes a
//! program writes that way get the impl (`crate::object_text`).
//!
//! A raising text method re-raises through the panic route, the channel a
//! raising callback of a builtin uses; `SmeltPyRepr` answers a plain `String`.

use smelt_hir::Symbol;
use smelt_mir::{HirOrigin, Mir, MirClass, MirClassProtocol, MirFunction};

use super::{EmitContext, EmitError, FunctionEmitter, Need};

/// The `impl SmeltPyRepr for <class>` text, or nothing when the class has no
/// `__repr__`.
pub(crate) fn python_text_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class_name: &str,
    impl_generics: &str,
    type_args: &str,
    str_method: Option<&MirFunction>,
    repr: Option<&MirFunction>,
) -> Result<String, EmitError> {
    let Some(repr_method) = repr else {
        return Ok(String::new());
    };
    let call = |function: &MirFunction| text_method_call(mir, context, function, "self");
    let repr_call = call(repr_method)?;
    let str_call = str_method
        .map(call)
        .transpose()?
        .unwrap_or_else(|| repr_call.clone());
    Ok(format!(
        "\nimpl{impl_generics} SmeltPyRepr for {class_name}{type_args} {{\n    fn py_repr(&self) -> String {{ {repr_call} }}\n    fn py_str(&self) -> String {{ {str_call} }}\n}}\n"
    ))
}

/// A call of the text method `function` (`__str__` or `__repr__`) on
/// `receiver`; an exception it raises goes through the panic route.
pub(crate) fn text_method_call(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    receiver: &str,
) -> Result<String, EmitError> {
    protocol_method_call(mir, context, function, (receiver, ""))
}

/// `receiver.function(args)`, where a trait's method that answers no error
/// calls a class's own: an exception it raises goes through the panic route.
pub(crate) fn protocol_method_call(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
    (receiver, args): (&str, &str),
) -> Result<String, EmitError> {
    let emitter = FunctionEmitter::new(mir, context, function)?;
    let HirOrigin::ClassMethod { method, .. } = function.origin else {
        return Err(EmitError::new(
            "a Python protocol target is not an instance method",
        ));
    };
    let name = emitter.method_rust_name(method)?;
    Ok(if function.can_throw {
        format!(
            "{receiver}.{name}({args}).unwrap_or_else(|smelt_error| smelt_panic_throw(smelt_error))"
        )
    } else {
        format!("{receiver}.{name}({args})")
    })
}

/// The `impl SmeltPyRepr for <class>` text of a class with no `__repr__`, whose
/// own `__str__` is `str_method` ([`EmitContext::has_object_text`]).
///
/// An instance held at the type of a class above its own is written by its own
/// class's impl.
pub(crate) fn object_text_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
    (class_name, impl_generics, type_args): (&str, &str, &str),
    str_method: Option<&MirFunction>,
) -> Result<String, EmitError> {
    let shown = crate::object_text::object_text_name(class)
        .and_then(|name| mir.symbols.get(name))
        .ok_or_else(|| EmitError::new("class without `object`'s text"))?;
    let object_text = format!(
        "format!({:?}, ::std::rc::Rc::as_ptr(&self.0).cast::<()>().addr())",
        format!("<{shown} object at {{:#x}}>")
    );
    let mut below = Vec::new();
    if context.is_polymorphic_class(class.name) {
        for concrete in crate::class_polymorphism::concrete_classes(
            mir,
            context.polymorphic_classes(),
            class.name,
        ) {
            if concrete != class.name && class_has_python_repr(mir, context, concrete) {
                below.extend(crate::class_polymorphism::descendant_handles(
                    mir, context, class, concrete,
                )?);
            }
        }
    }
    let text = |method: &str, own: &str| {
        if below.is_empty() {
            return own.to_owned();
        }
        let probes = below
            .iter()
            .map(|crate::class_polymorphism::DescendantHandle { name, args, .. }| {
                format!(
                    "let smelt_any = match smelt_any.downcast::<{record_cell}>() {{ Ok(smelt_cell) => return SmeltPyRepr::{method}(&{name}(smelt_cell)), Err(smelt_other) => smelt_other }}; ", record_cell = crate::record_cell::cell_type(&name, &args))
            })
            .collect::<Vec<_>>()
            .concat();
        format!("let smelt_any = self.0.clone().smelt_any(); {probes}let _ = smelt_any; {own}")
    };
    let str_call = match str_method {
        Some(method) => text_method_call(mir, context, method, "self")?,
        None => object_text.clone(),
    };
    Ok(format!(
        "\nimpl{impl_generics} SmeltPyRepr for {class_name}{type_args} {{\n    fn py_repr(&self) -> String {{ {repr} }}\n    fn py_str(&self) -> String {{ {str_text} }}\n}}\n",
        repr = text("py_repr", &object_text),
        str_text = text("py_str", &str_call)
    ))
}

/// Whether the class named `class` has a `SmeltPyRepr` impl.
pub(crate) fn class_has_python_repr(mir: &Mir, context: &EmitContext, class: Symbol) -> bool {
    context.has_object_text(class)
        || mir.classes.iter().any(|candidate| {
            candidate.name == class
                && candidate
                    .protocols
                    .iter()
                    .any(|protocol| matches!(protocol, MirClassProtocol::Repr { .. }))
        })
}

/// The `impl SmeltPyExceptionObject for <class>` text of a Python exception
/// class (`MirClassProtocol::PyException`, `docs/design/python-exceptions.md`).
///
/// The class is a reference class (`crate::classify`), so its instance is one
/// shared cell: `smelt_any` hands that cell out for the checked downcast an
/// `except C as e` binds, and `py_classes` answers the chain of the cell's
/// runtime class, tested by the same `Any::is` probes, deepest class first.
/// The texts are the class's `SmeltPyRepr` impl (its `__str__`/`__repr__`,
/// which the frontend gives every exception root), and `py_args` calls the
/// synthesized `args` getter.
#[expect(
    clippy::too_many_arguments,
    reason = "one class impl and its rendering context"
)]
pub(crate) fn python_exception_impl_text(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    class_name: &str,
    impl_generics: &str,
    type_args: &str,
    builtin_base: Symbol,
    (args_getter, context_getter): (&MirFunction, Option<&MirFunction>),
) -> Result<String, EmitError> {
    if !context.is_reference_class(class) {
        return Err(EmitError::new(
            "a Python exception class must be a reference class",
        ));
    }
    let emitter = FunctionEmitter::new(mir, context, args_getter)?;
    let call_of = |getter: &MirFunction| -> Result<String, EmitError> {
        let HirOrigin::ClassMethod { method, .. } = getter.origin else {
            return Err(EmitError::new(
                "a getter of a Python exception is not an instance method",
            ));
        };
        Ok(format!("self.{}()", emitter.method_rust_name(method)?))
    };
    let args_call = call_of(args_getter)?;
    let context_text = context_getter
        .map(call_of)
        .transpose()?
        .map_or_default(|call| {
            format!("    fn py_context(&self) -> SmeltPyExceptionContext {{ {call} }}\n")
        });
    let builtin = mir
        .symbols
        .get(builtin_base)
        .ok_or_else(|| EmitError::new("a Python exception's builtin base has no name"))?;
    let builtin_chain = smelt_stdlib::py_exceptions::builtin_exception_chain(builtin)
        .ok_or_else(|| EmitError::new(format!("`{builtin}` is not a builtin exception class")))?;
    let chain_literal = |concrete: Symbol| -> Result<String, EmitError> {
        let mut names = Vec::new();
        let mut current = Some(concrete);
        let mut seen = std::collections::HashSet::new();
        while let Some(symbol) = current {
            if !seen.insert(symbol) {
                break;
            }
            names.push(crate::class_identity::identity_literal(mir, symbol));
            current = crate::classes::find_class(mir, symbol).and_then(|found| found.base);
        }
        names.extend(builtin_chain.iter().map(|name| format!("{name:?}")));
        Ok(format!("&[{}]", names.join(", ")))
    };
    let class_literal = |concrete: Symbol| -> Result<String, EmitError> {
        let shown = crate::classes::find_class(mir, concrete)
            .and_then(super::py_exception::shown_exception_class)
            .and_then(|name| mir.symbols.get(name));
        let chain = chain_literal(concrete)?;
        Ok(super::py_exception::exception_class_literal(&chain, shown))
    };
    // What the instance's runtime class answers, probed deepest class first.
    let by_runtime_class =
        |answer: &dyn Fn(Symbol) -> Result<String, EmitError>| -> Result<String, EmitError> {
            if !context.is_polymorphic_class(class) {
                return answer(class);
            }
            let concrete = crate::class_polymorphism::concrete_classes(
                mir,
                context.polymorphic_classes(),
                class,
            );
            let mut probes = String::new();
            for candidate in concrete.iter().rev().filter(|found| **found != class) {
                let cell = crate::record_cell::cell_type(&emitter.type_rust_name(*candidate)?, "");
                probes.push_str(&format!(
                    "if smelt_any.is::<{cell}>() {{ return {}; }} ",
                    answer(*candidate)?
                ));
            }
            Ok(format!(
                "let smelt_any = SmeltPyExceptionObject::smelt_any(self); {probes}let _ = smelt_any; {}",
                answer(class)?
            ))
        };
    let any_text = if context.is_polymorphic_class(class) {
        "::std::rc::Rc::clone(&self.0).smelt_any()"
    } else {
        "{ let smelt_cell: ::std::rc::Rc<dyn ::std::any::Any> = self.0.clone(); smelt_cell }"
    };
    let classes_text = by_runtime_class(&chain_literal)?;
    let class_text = if context.demand().has(Need::PyExceptionClass) {
        format!(
            "    fn py_class(&self) -> SmeltPyExceptionClass {{ {} }}\n",
            by_runtime_class(&class_literal)?
        )
    } else {
        String::new()
    };
    Ok(format!(
        "\nimpl{impl_generics} SmeltPyExceptionObject for {class_name}{type_args} {{\n    fn smelt_any(&self) -> ::std::rc::Rc<dyn ::std::any::Any> {{ {any_text} }}\n    fn py_classes(&self) -> &'static [&'static str] {{ {classes_text} }}\n{class_text}{context_text}    fn py_args(&self) -> SmeltPyExceptionArgs {{ {args_call} }}\n    fn py_text(&self) -> String {{ SmeltPyRepr::py_str(self) }}\n    fn py_text_repr(&self) -> String {{ SmeltPyRepr::py_repr(self) }}\n}}\n"
    ))
}
