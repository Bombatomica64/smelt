//! A class value at an object type: a structural view of the class's statics
//! (`crate::structural_views`, [`StructuralViews::statics_converts`]).
//!
//! `const o: { version: number } = Config` hands JavaScript the class itself:
//! `Config.version = 9` is read back as `o.version`, and `o.version = 11` is
//! `Config.version`. The statics are no record a view could be unsized from,
//! so the class gets a statics view, `<Class>SmeltStaticsView`, that
//! implements the view trait of each object type its value converts to, with
//! accessors that read and write the statics where they live:
//!
//! ```text
//! struct ConfigSmeltStaticsView;                  // a module-level class
//! struct LocalSmeltStaticsView(Local__smelt_statics); // a per-evaluation class's frame
//! impl VersionedSmeltView for ConfigSmeltStaticsView {
//!     fn version(&self) -> SmeltFieldRead<'_, f64> { SmeltFieldRead::Owned(<static read>) }
//!     fn version_mut(&self) -> SmeltFieldWrite<'_, f64> {
//!         SmeltFieldWrite::converted(<static read>, move |smelt_value| <static store>)
//!     }
//!     ..
//! }
//! ```
//!
//! - **Where the statics live.** A module-level class keeps each mutable
//!   static in a global: its view is a unit struct whose accessors read and
//!   store the globals. A class declared in a function keeps them in its
//!   evaluation's frame record (`smelt_hir::Class::statics_of`): its view
//!   holds the frame and lends the frame's fields.
//! - **One object.** A class has one view (`smelt_shared`), a frame one per
//!   frame (`smelt_view_of`), so two views of the class are `===`.
//! - **A static method** answers a function-typed property as a function
//!   value that calls it (`structural_views::statics_property`).
//! - **Erased**, the view is the class value itself.
//!
//! [`StructuralViews::statics_converts`]: crate::structural_views::StructuralViews::statics_converts

use std::collections::HashSet;

use super::static_dispatch::StaticStoreTarget;
use super::types::MutablePrefix;
use super::*;
use crate::rust::RustExpr;
use crate::structural_views::{
    StaticsProperty, accessor_names, statics_property, upcast_method_name, view_trait_name,
};

/// The Rust name of the statics view of `class` (a class, or a
/// per-evaluation class's frame, whose view takes the class's name); claimed
/// with the class (`names::plan`).
pub(crate) fn statics_view_type_name(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
) -> Result<String, EmitError> {
    let owner = crate::classes::find_class(mir, class)
        .and_then(|found| found.statics_of)
        .unwrap_or(class);
    Ok(format!(
        "{}SmeltStaticsView",
        context.names().type_name(owner)?.as_str()
    ))
}

/// The panicking write-back of a property a view answers without storage.
/// `structural_views::statics_share` admits such a property only when no
/// body writes it through the view's type.
fn no_storage_write(class_source: &str) -> String {
    format!(
        "move |_| panic!(\"a write through a view of the statics of `{class_source}` has no storage\")"
    )
}

impl FunctionEmitter<'_> {
    /// The class whose name the statics view of `class` (a class, or a
    /// per-evaluation class's frame) takes.
    fn statics_owner(&self, class: Symbol) -> Symbol {
        crate::classes::find_class(self.mir, class)
            .and_then(|found| found.statics_of)
            .unwrap_or(class)
    }

    /// The Rust name of the statics view of `class`.
    fn statics_view_name(&self, class: Symbol) -> Result<String, EmitError> {
        statics_view_type_name(self.mir, self.context, class)
    }

    /// The value of a module-level class, read from `operand`, at the type
    /// `target`, when `target` is (an optional of) a view target the class's
    /// statics are viewed as: the class's one statics view, unsized to the
    /// target's handle.
    pub(super) fn class_statics_view_expr(
        &self,
        operand: &Operand,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(local) = operand.local() else {
            return Ok(None);
        };
        let Some(class) = crate::classify::class_value_locals(&self.function.blocks)
            .get(&local)
            .copied()
        else {
            return Ok(None);
        };
        let mut wrappers = 0_usize;
        let mut slot = target;
        while let Some(Type::Optional(inner, _)) = self.mir.types.get(slot) {
            wrappers = wrappers.saturating_add(1);
            slot = *inner;
        }
        let Some(Type::Class { name, args }) = self.mir.types.get(slot) else {
            return Ok(None);
        };
        if !args.is_empty()
            || !self
                .context
                .structural_views()
                .statics_converts(class, *name)
        {
            return Ok(None);
        }
        let mut text = format!(
            "{}({}::smelt_shared())",
            self.type_rust_name(*name)?,
            self.statics_view_name(class)?
        );
        for _ in 0..wrappers {
            text = format!("Some({text})");
        }
        Ok(Some(RustExpr::atom(text)))
    }

    /// The frame `value` of a per-evaluation class viewed as the view target
    /// `target`: the frame's one statics view, unsized to the target's
    /// handle.
    pub(super) fn frame_statics_view_text(
        &self,
        frame: Symbol,
        target: Symbol,
        value: &RustExpr,
    ) -> Result<String, EmitError> {
        Ok(format!(
            "{}({}::smelt_view_of(&{}))",
            self.type_rust_name(target)?,
            self.statics_view_name(frame)?,
            value.tight()
        ))
    }

    /// The statics view of `class` (a module-level class, or a per-evaluation
    /// class's frame) and its impl of the view trait of every target its
    /// value converts to; empty when it converts to none.
    pub(crate) fn class_statics_view_text(
        &self,
        class: Symbol,
        erases: bool,
    ) -> Result<String, EmitError> {
        let targets = self.context.structural_views().statics_targets(class);
        if targets.is_empty() {
            return Ok(String::new());
        }
        let view = self.statics_view_name(class)?;
        let owner_source = self.symbol_source_name(self.statics_owner(class))?;
        let frame = crate::classes::find_class(self.mir, class)
            .is_some_and(|found| found.statics_of.is_some());
        let mut out = if frame {
            let frame_type = self.type_rust_name(class)?;
            format!(
                "/// The statics of one evaluation of `{owner_source}`, its frame, viewed as an object (`crate::structural_views`).\n#[derive(Debug)]\nstruct {view}({frame_type});\nimpl {view} {{\n    /// The one view of `smelt_frame`: every conversion of it is the same object.\n    fn smelt_view_of(smelt_frame: &{frame_type}) -> ::std::rc::Rc<Self> {{\n        thread_local! {{ static SMELT_VIEWS: ::std::cell::RefCell<::std::collections::HashMap<usize, ::std::rc::Weak<{view}>>> = ::std::cell::RefCell::new(::std::collections::HashMap::new()); }}\n        let smelt_key = ::std::rc::Rc::as_ptr(&smelt_frame.0) as usize;\n        SMELT_VIEWS.with(|smelt_views| {{\n            let mut smelt_views = smelt_views.borrow_mut();\n            if let Some(smelt_view) = smelt_views.get(&smelt_key).and_then(::std::rc::Weak::upgrade) {{ return smelt_view; }}\n            smelt_views.retain(|_, smelt_view| smelt_view.strong_count() > 0);\n            let smelt_view = ::std::rc::Rc::new({view}(smelt_frame.clone()));\n            smelt_views.insert(smelt_key, ::std::rc::Rc::downgrade(&smelt_view));\n            smelt_view\n        }})\n    }}\n}}\n"
            )
        } else {
            format!(
                "/// The statics of `{owner_source}`, viewed as an object (`crate::structural_views`).\n#[derive(Debug)]\nstruct {view};\nimpl {view} {{\n    /// The one view of the class: every conversion is the same object.\n    fn smelt_shared() -> ::std::rc::Rc<Self> {{\n        thread_local! {{ static SMELT_SHARED: ::std::rc::Rc<{view}> = ::std::rc::Rc::new({view}); }}\n        SMELT_SHARED.with(::std::rc::Rc::clone)\n    }}\n}}\n"
            )
        };
        for target in targets {
            out.push_str(&self.statics_view_impl_text(class, frame, &view, *target, erases)?);
            out.push('\n');
        }
        Ok(out)
    }

    /// `impl <Target>SmeltView for <Class>SmeltStaticsView`.
    fn statics_view_impl_text(
        &self,
        class: Symbol,
        frame: bool,
        view: &str,
        target: Symbol,
        erases: bool,
    ) -> Result<String, EmitError> {
        let shape = crate::structural_views::is_viewable_shape(self.mir, target)
            .ok_or_else(|| EmitError::new("a statics view target is not an object shape"))?;
        let fields = crate::classes::effective_interface_fields(self.mir, shape);
        let names = accessor_names(self.mir, self.context, &fields);
        let owner_source = self.symbol_source_name(self.statics_owner(class))?;
        let no_type_params = HashSet::new();
        let mut methods = Vec::new();
        for field in &fields {
            let Some(accessors) = names.get(&field.name) else {
                continue;
            };
            let field_type = FunctionEmitter::type_text_for_with_scoped_type_params(
                self.mir,
                self.context,
                field.ty,
                &TypeSubstitution::lexical(&no_type_params),
            )?;
            let property = statics_property(self.mir, class, field).ok_or_else(|| {
                EmitError::new("a class's statics do not answer a property of their view")
            })?;
            let (read, write) = match property {
                StaticsProperty::Data { held, .. } if frame => {
                    self.frame_property_text(field, held)?
                }
                StaticsProperty::Data { held, .. } => {
                    self.static_property_text(class, field, held, owner_source)?
                }
                StaticsProperty::Method(method) => {
                    let value = self.static_method_value_text(class, frame, method, field.ty)?;
                    (
                        format!("SmeltFieldRead::Owned({value})"),
                        format!(
                            "SmeltFieldWrite::converted({value}, {})",
                            no_storage_write(owner_source)
                        ),
                    )
                }
            };
            methods.push(format!(
                "fn {}(&self) -> SmeltFieldRead<'_, {field_type}> {{ {read} }}",
                accessors.get
            ));
            methods.push(format!(
                "fn {}(&self) -> SmeltFieldWrite<'_, {field_type}> {{ {write} }}",
                accessors.get_mut
            ));
        }
        methods.push(
            "fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any> { self }"
                .to_owned(),
        );
        methods.push(format!(
            "fn smelt_debug(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{ formatter.write_str(\"[class {owner_source}]\") }}"
        ));
        if erases {
            // Erased, the view is what JavaScript holds: the class itself (a
            // frame's erasure is its evaluation's class value).
            let erasure = if frame {
                "IntoSmeltUnknown::into_smelt_unknown(self.0.clone())".to_owned()
            } else {
                self.class_value(class, None)?.delimited().to_owned()
            };
            methods.push(format!(
                "fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown {{ {erasure} }}"
            ));
        }
        for further in self.context.structural_views().targets(target) {
            let further_type = self.type_rust_name(*further)?;
            methods.push(format!(
                "fn {}(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn {}> {{ self }}",
                upcast_method_name(&further_type),
                view_trait_name(&further_type)
            ));
        }
        Ok(format!(
            "#[allow(non_snake_case, unused_variables, clippy::all)]\nimpl {} for {view} {{ {} }}",
            view_trait_name(&self.type_rust_name(target)?),
            methods.join(" ")
        ))
    }

    /// The accessor bodies of the property `field` answered by the frame
    /// field stored at `held`: lent from the frame's cell at the same type,
    /// converted at a wider one.
    fn frame_property_text(
        &self,
        field: &MirField,
        held: TypeId,
    ) -> Result<(String, String), EmitError> {
        let stored = self.context.names().field_text(self.mir, field.name);
        if held == field.ty {
            return Ok((
                format!(
                    "SmeltFieldRead::Cell(::std::cell::Ref::map(::std::cell::RefCell::borrow(&self.0.0), |smelt_inner| &smelt_inner.{stored}))"
                ),
                format!(
                    "SmeltFieldWrite::Cell(::std::cell::RefMut::map(::std::cell::RefCell::borrow_mut(&self.0.0), |smelt_inner| &mut smelt_inner.{stored}))"
                ),
            ));
        }
        let current = crate::structural_views::widened_value_text(
            self.mir,
            self.context,
            &format!("::std::cell::RefCell::borrow(&self.0.0).{stored}.clone()"),
            held,
            field.ty,
        )?;
        let narrowed = crate::structural_views::narrowed_value_text(
            self.mir,
            self.context,
            "smelt_value",
            field.ty,
            held,
        )?;
        Ok((
            format!("SmeltFieldRead::Owned({current})"),
            format!(
                "SmeltFieldWrite::converted({current}, move |smelt_value| {{ let smelt_stored = {narrowed}; ::std::cell::RefCell::borrow_mut(&self.0.0).{stored} = smelt_stored; }})"
            ),
        ))
    }

    /// The accessor bodies of the property `field` answered by the static
    /// field of the module-level class `class` stored at `held`: read from
    /// where it lives, written back to its storage.
    fn static_property_text(
        &self,
        class: Symbol,
        field: &MirField,
        held: TypeId,
        owner_source: &str,
    ) -> Result<(String, String), EmitError> {
        let access = self
            .static_field_access(class, field.name)?
            .ok_or_else(|| EmitError::new("a static a view reads is not declared"))?;
        let current = crate::structural_views::widened_value_text(
            self.mir,
            self.context,
            access.read.delimited(),
            held,
            field.ty,
        )?;
        let stored = crate::structural_views::narrowed_value_text(
            self.mir,
            self.context,
            "smelt_value",
            field.ty,
            held,
        )?;
        let write_back = match access.store {
            Some(StaticStoreTarget::Global(global)) => format!(
                "move |smelt_value| {{ let smelt_stored = {stored}; {}; }}",
                self.global_store_text(global, &RustExpr::path("smelt_stored"))
            ),
            Some(StaticStoreTarget::Inherited(entry)) => format!(
                "move |smelt_value| {{ let smelt_stored = {stored}; let _ = {}; }}",
                crate::classes::inherited_static_write_text(
                    self.mir,
                    self.context,
                    &entry,
                    "smelt_stored",
                )
                .ok_or_else(|| EmitError::new("inherited static has no setter"))?
            ),
            None => no_storage_write(owner_source),
        };
        Ok((
            format!("SmeltFieldRead::Owned({current})"),
            format!("SmeltFieldWrite::converted({current}, {write_back})"),
        ))
    }

    /// The static method `method` of `class` (a frame's method when `frame`)
    /// as a function value of type `value_ty` (`structural_views::method_answers`
    /// holds): a closure taking the value's arguments in the callback ABI and
    /// passing each in the method's own. A throw crosses as the value's type
    /// carries it: in its `Result`, or unwinding.
    fn static_method_value_text(
        &self,
        class: Symbol,
        frame: bool,
        method: FuncId,
        value_ty: TypeId,
    ) -> Result<String, EmitError> {
        let Some(Type::Function(function)) = self.mir.types.get(value_ty) else {
            return Err(EmitError::new(
                "a static method answers a property that is no function",
            ));
        };
        let target = self
            .function_by_id(method)
            .ok_or_else(|| EmitError::new("a viewed static method is not declared"))?;
        let no_type_params = HashSet::new();
        let substitution = TypeSubstitution::lexical(&no_type_params);
        let method_emitter = FunctionEmitter::new(self.mir, self.context, target)?;
        let mut params = Vec::new();
        let mut args = Vec::new();
        let (capture, callee, receiver) = if let HirOrigin::ClassMethod { method: name, .. } =
            target.origin
            && frame
        {
            (
                "let smelt_frame = self.0.clone(); ",
                format!("smelt_frame.{}", self.method_rust_name(name)?),
                1,
            )
        } else if let HirOrigin::ClassStaticMethod { class: owner, .. } = target.origin
            && !frame
        {
            {
                if self
                    .context
                    .static_receivers()
                    .receiver_class(method)
                    .is_some()
                {
                    args.push(crate::static_receiver::receiver_argument(
                        &self.type_rust_name(class)?,
                    ));
                }
                (
                    "",
                    format!(
                        "{}::{}",
                        self.type_rust_name(owner)?,
                        static_method_rust_name(self.context, method)?
                    ),
                    0,
                )
            }
        } else {
            return Err(EmitError::new(
                "a viewed static method is not a static method",
            ));
        };
        let locals = target.params.get(receiver..).unwrap_or_default();
        for (index, (param, local)) in function.params.iter().zip(locals).enumerate() {
            let passed = self.callback_param_type(
                function,
                index,
                *param,
                &substitution,
                MutablePrefix::Apply,
            )?;
            let declared = method_emitter.parameter_decl_type(*local)?.into_string();
            let name = format!("smelt_arg{index}");
            let arg = if passed == declared {
                name.clone()
            } else if passed.strip_prefix('&') == Some(declared.as_str()) {
                format!("{name}.clone()")
            } else if declared.strip_prefix('&') == Some(passed.as_str()) {
                format!("&{name}")
            } else if let Some(owned) = declared.strip_prefix("&mut ")
                && (passed == owned || passed.strip_prefix('&') == Some(owned))
            {
                format!("&mut {name}.clone()")
            } else {
                return Err(EmitError::new(
                    "a viewed static method takes a parameter in an ABI its value type does not",
                ));
            };
            params.push(format!("{name}: {passed}"));
            args.push(arg);
        }
        let call = format!("{callee}({})", args.join(", "));
        let body = match (
            self.call_is_throwing(target),
            self.function_value_call_is_fallible(function),
        ) {
            (false, true) => format!("Ok({call})"),
            (true, false) => format!(
                "match {call} {{ Ok(smelt_value) => smelt_value, Err(smelt_error) => smelt_panic_throw(smelt_error) }}"
            ),
            _ => call,
        };
        Ok(format!(
            "{{ {capture}let smelt_method: {} = ::std::rc::Rc::new(move |{}| {body}); smelt_method }}",
            self.rendered_type(value_ty)?,
            params.join(", ")
        ))
    }
}
