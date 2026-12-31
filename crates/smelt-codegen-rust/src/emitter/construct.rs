//! Emission for JavaScript `[[Construct]]` and value-target `instanceof`.
//!
//! Both nodes ask a question about a function value that only the runtime can
//! answer — what the callee's `prototype` object is, and what a value's
//! prototype chain reaches — so both lower to one prelude helper each
//! (`smelt_construct`, `smelt_instance_of_value`; see
//! `smelt-runtime`'s `function_object.rs`). The emitter's whole job here is to erase
//! the operands to `SmeltUnknown`, which is the honest ABI: the constructor is
//! reached through a value whose identity is only known at runtime, and the
//! constructed object's shape is whatever the constructor decided.

use crate::class_identity::class_tag;
use crate::rust::RustExpr;
use smelt_hir::{Type, TypeId};
use smelt_mir::{Mir, Operand};

use super::{EmitContext, EmitError, FunctionEmitter};

impl FunctionEmitter<'_> {
    /// Render JavaScript `new callee(args)` through a function value.
    ///
    /// The callee is erased because construction reaches it as a VALUE: a
    /// typed `Rc<dyn Fn(..)>` and a `SmeltUnknown::Function` are the same
    /// JavaScript function, and the runtime helper needs the erased form to
    /// read its `prototype` property and to install a receiver for the call.
    /// The construction itself yields `SmeltUnknown` — a constructor decides
    /// its own result — so the value is extracted at the destination type,
    /// which is what lets `new f()` sit in a statement position (`()`) or feed
    /// a concretely typed binding.
    pub(super) fn construct_expr(
        &self,
        callee: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let callee_text = self.erase(callee)?;
        let arg_texts = args
            .iter()
            .map(|arg| self.erase(arg))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let call_text = RustExpr::chain(format!(
            "smelt_construct({callee_text}, ::std::vec![{arg_texts}])",
            callee_text = callee_text.delimited()
        ));
        self.extract_rendered(&call_text, dest_ty, &self.render_scope())
    }

    /// Render `new callee(...args)`: [`Self::construct_expr`] on a list.
    pub(super) fn construct_spread_expr(
        &self,
        callee: &Operand,
        args: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let callee_text = self.erase(callee)?;
        let list_ty = self.type_id(Type::List(self.type_id(Type::Unknown)?))?;
        let args_text = self.value_at_type(args, list_ty)?.postfix(".to_vec()");
        let call_text = RustExpr::chain(format!(
            "smelt_construct({callee_text}, {args_text})",
            callee_text = callee_text.delimited(),
            args_text = args_text.delimited()
        ));
        self.extract_rendered(&call_text, dest_ty, &self.render_scope())
    }

    /// Render `new value.constructor(args)` on an erased `value`.
    pub(super) fn construct_like_expr(
        &self,
        value: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value_text = self.erase(value)?;
        let arg_texts = args
            .iter()
            .map(|arg| self.erase(arg))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let call_text = RustExpr::chain(format!(
            "smelt_construct_like({value_text}, ::std::vec![{arg_texts}])",
            value_text = value_text.delimited()
        ));
        self.extract_rendered(&call_text, dest_ty, &self.render_scope())
    }

    /// Render a class read as a value.
    ///
    /// Which classes it covers is computed here, where every class is known: an
    /// instance only records its own class, so `instanceof` needs the subclass set.
    pub(super) fn class_value(
        &self,
        class: smelt_hir::Symbol,
        constructor: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let is_abstract =
            || crate::classes::find_class(self.mir, class).is_some_and(|class| class.is_abstract);
        let constructor_text = match constructor {
            Some(constructor) => self.erase(constructor)?,
            // It is a function all the same: a constructor type holds it.
            None if is_abstract() => RustExpr::chain(format!(
                "smelt_abstract_constructor({:?})",
                self.symbol_source_name(class)?
            )),
            None => RustExpr::undefined(),
        };
        self.class_value_through(class, &constructor_text)
    }

    /// The class `class` as a value that constructs through `constructor_text`.
    pub(super) fn class_value_through(
        &self,
        class: smelt_hir::Symbol,
        constructor_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let mut covered = vec![class_tag(self.mir, class)];
        for candidate in &self.mir.classes {
            let mut base = candidate.base;
            while let Some(name) = base {
                if name == class {
                    covered.push(class_tag(self.mir, candidate.name));
                    break;
                }
                base = crate::classes::find_class(self.mir, name).and_then(|found| found.base);
            }
        }
        // Static methods are own properties of the class object
        // (`class_proto::class_static_entries`).
        let methods = crate::class_proto::class_static_entries(self.mir, self.context, class)?;
        let method_keys = methods
            .iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        let mut statics = methods
            .into_iter()
            .map(|(key, adapter)| {
                format!(
                    "({key:?}.to_owned(), {adapter})",
                    adapter = adapter.delimited()
                )
            })
            .collect::<Vec<_>>();
        statics.extend(self.class_value_static_hooks(class, &method_keys)?);
        let statics_text = if statics.is_empty() {
            "Vec::new()".to_owned()
        } else {
            format!("vec![{}]", statics.join(", "))
        };
        let value = format!(
            "smelt_class_value({:?}, {:?}, {constructor_text}, {statics_text})",
            covered[0],
            covered.join(","),
            constructor_text = constructor_text.delimited()
        );
        let views = self.context.structural_views();
        Ok(RustExpr::chain(if views.untyped_sides().contains(&class) {
            // A conversion of the value to an interface finds the class by it.
            let side = crate::structural_views::static_side_name(&self.type_rust_name(class)?);
            format!("smelt_class_with_side({value}, {side}::of_class())")
        } else {
            value
        }))
    }

    /// A class read as a value of type `dest_ty`: a slot of an object type
    /// whose properties are the class's statics takes a view of the class
    /// (`crate::structural_views`), any other the runtime constructor object.
    pub(super) fn class_value_at(
        &self,
        class: smelt_hir::Symbol,
        constructor: Option<&Operand>,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value = self.class_value(class, constructor)?;
        let target = match self.mir.types.get(dest_ty) {
            Some(Type::Unknown) => return Ok(value),
            Some(Type::Class { name, .. }) => *name,
            _ => return self.extract_rendered(&value, dest_ty, &self.render_scope()),
        };
        if !self
            .context
            .structural_views()
            .views_static_side(class, target)
        {
            return self.extract_rendered(&value, dest_ty, &self.render_scope());
        }
        let side = crate::structural_views::static_side_name(&self.type_rust_name(class)?);
        let target_type = self.type_rust_name(target)?;
        let mut held = format!("{side}::of_class()");
        if self.context.structural_views().is_closed(target) {
            held = crate::structural_views::cases::case_text(&target_type, &side, &held);
        }
        let view = format!("{target_type}({held})");
        // The class value the view erases to is one per class, and takes its
        // constructor from the first read that knows it.
        Ok(if constructor.is_some() {
            RustExpr::atom(format!("{{ let _ = {}; {view} }}", value.delimited()))
        } else {
            RustExpr::atom(view)
        })
    }

    /// The statics of `class` as an object view reaches them
    /// (`crate::structural_views::static_side_text`), and the class value the
    /// view erases to.
    pub(crate) fn static_side(
        mir: &Mir,
        context: &EmitContext,
        class: smelt_hir::Symbol,
    ) -> Result<(Vec<crate::structural_views::StaticSideField>, String), EmitError> {
        let host = mir
            .functions
            .first()
            .ok_or_else(|| EmitError::new("a class is viewed in a program without functions"))?;
        let emitter = FunctionEmitter::new(mir, context, host)?;
        let found = crate::classes::find_class(mir, class)
            .ok_or_else(|| EmitError::new("a class viewed as an object is not declared"))?;
        let mut statics = Vec::new();
        let stored = RustExpr::path("smelt_stored");
        for field in &found.static_fields {
            let (read, store) = if field.inherited.is_some() {
                let Some((read, store)) = crate::classes::inherited_static_read_text(
                    mir, context, field,
                )
                .zip(crate::classes::inherited_static_write_text(
                    mir,
                    context,
                    field,
                    "smelt_stored",
                )) else {
                    continue;
                };
                (read, format!("let _ = {store}"))
            } else if let Some(global) = field.global {
                (
                    emitter.global_get_expr(global)?.delimited().to_owned(),
                    emitter.global_store_text(global, &stored),
                )
            } else {
                continue;
            };
            statics.push(crate::structural_views::StaticSideField {
                name: field.name,
                ty: field.ty,
                read,
                store,
            });
        }
        let erased = emitter.class_value(class, None)?.delimited().to_owned();
        Ok((statics, erased))
    }

    /// The class value of `class`, built outside any function of the program.
    pub(crate) fn class_value_text(
        mir: &Mir,
        context: &EmitContext,
        class: smelt_hir::Symbol,
    ) -> Result<String, EmitError> {
        let host = mir.functions.first().ok_or_else(|| {
            EmitError::new("a class value is built in a program without functions")
        })?;
        let emitter = FunctionEmitter::new(mir, context, host)?;
        Ok(emitter.class_value(class, None)?.delimited().to_owned())
    }

    /// The static-field entries of a class value, besides its methods.
    ///
    /// - `__smelt_static_get`: a closure answering every static data field
    ///   the class declares or inherits (nearest declaration wins) from where
    ///   it lives: a field with storage (every mutable one, and a `readonly`
    ///   one evaluated from an expression) from its global, a `readonly`
    ///   literal from the literal. The runtime asks it on a read of a missing
    ///   own property (`smelt_get_object_field`).
    /// - `__smelt_static_set`: a closure writing the class's OWN mutable
    ///   statics to their storage, answering `true` for a key it stored;
    ///   every erased property write calls it (`smelt_class_static_write`),
    ///   so a class value never holds a copy a direct `Box.PI = v` would
    ///   leave stale. A write to an inherited static is not routed to the
    ///   ancestor's storage: in JavaScript it creates an own property.
    /// - `__smelt_class_fields`: `[key, own]` pairs naming the static data
    ///   fields in JavaScript's enumeration order: the class's own in
    ///   definition order, then each ancestor's. Static fields are own
    ///   ENUMERABLE properties of the class (`Object.keys(Box)`); its `name`
    ///   and static methods are not.
    /// - `__smelt_class_methods`: the static method keys the class value
    ///   holds as own properties (`methods`), which enumeration skips.
    ///
    /// The runtime builds the enumerable view from the last two
    /// (`smelt_class_value_view`). `#private` statics are never properties.
    fn class_value_static_hooks(
        &self,
        class: smelt_hir::Symbol,
        methods: &[String],
    ) -> Result<Vec<String>, EmitError> {
        let mut readable = Vec::new();
        let mut writable = Vec::new();
        let mut enumerable = Vec::new();
        let mut current = crate::classes::find_class(self.mir, class);
        let mut own = true;
        let mut seen = std::collections::HashSet::new();
        // The class's accessor pairs for the statics it inherits
        // (`smelt_hir::StaticField::inherited`), by key. Each is listed where
        // its ancestor declares it, so the enumeration keeps JavaScript's
        // order (the class's own statics, then each ancestor's in definition
        // order), and is read through the getter, written through the setter
        // and own only once written. An intermediate ancestor's own inherited
        // entry for the same static is the ancestor's, not this class's.
        let mut inherited: std::collections::HashMap<String, &smelt_mir::MirStaticField> =
            std::collections::HashMap::new();
        while let Some(found) = current {
            for field in &found.static_fields {
                if matches!(field.visibility, smelt_hir::Visibility::Hidden) {
                    continue;
                }
                let key = self.symbol_source_name(field.name)?.to_owned();
                if field.inherited.is_some() {
                    if own {
                        inherited.insert(key, field);
                    }
                    continue;
                }
                if !seen.insert(key.clone()) {
                    continue;
                }
                if let Some(accessor) = inherited.get(&key).copied()
                    && let Some(access) = accessor.inherited
                {
                    let read = crate::classes::inherited_static_read_text(
                        self.mir,
                        self.context,
                        accessor,
                    )
                    .ok_or_else(|| EmitError::new("inherited static has no getter"))?;
                    readable.push((key.clone(), RustExpr::chain(read), accessor.ty));
                    enumerable.push((key.clone(), false, Some(access.own)));
                    writable.push((key, StaticStore::Inherited(accessor.clone()), accessor.ty));
                    continue;
                }
                let read = match field.global {
                    Some(global) => self.global_get_expr(global)?,
                    None if field.value.is_some() => crate::classes::materialized_static_value(
                        field.value.as_ref(),
                        self.mir.types.get(field.ty),
                    ),
                    None => continue,
                };
                readable.push((key.clone(), read, field.ty));
                enumerable.push((key.clone(), own, None));
                if own
                    && field.mutable
                    && let Some(global) = field.global
                {
                    writable.push((key, StaticStore::Global(global), field.ty));
                }
            }
            own = false;
            current = found
                .base
                .and_then(|base| crate::classes::find_class(self.mir, base));
        }
        let carrier = self.carrier()?;
        let fields_text = enumerable
            .iter()
            .map(|(key, is_own, own_flag)| {
                // A declared static's ownership is settled; an inherited one's
                // is asked when the view is built, through a probe of its own
                // flag: the class owns it from its first write on.
                let ownership = match own_flag {
                    None => format!("SmeltUnknown::Bool({is_own})"),
                    Some(flag) => format!(
                        "SmeltUnknown::Function(::std::rc::Rc::new(move |_smelt_args: Vec<SmeltUnknown>| Ok(SmeltUnknown::Bool({}))))",
                        self.global_get_expr(*flag)?.delimited()
                    ),
                };
                Ok(format!("SmeltUnknown::Array(vec![SmeltUnknown::String({key:?}.into()), {ownership}].into())"))
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        let methods_text = methods
            .iter()
            .map(|key| format!("SmeltUnknown::String({key:?}.into())"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut entries = vec![
            self.carrier_format(carrier, format_args!(
                "(\"{fields_marker}\".to_owned(), SmeltUnknown::Array(::std::vec::Vec::<SmeltUnknown>::from([{fields_text}]).into()))",
                fields_marker = smelt_stdlib::runtime_symbols::markers::SMELT_CLASS_FIELDS
            )),
            self.carrier_format(carrier, format_args!(
                "(\"{methods_marker}\".to_owned(), SmeltUnknown::Array(::std::vec::Vec::<SmeltUnknown>::from([{methods_text}]).into()))",
                methods_marker = smelt_stdlib::runtime_symbols::markers::SMELT_CLASS_METHODS
            )),
        ];
        if readable.is_empty() {
            return Ok(entries);
        }
        let key_text = "let smelt_static_key = match smelt_args.first() { Some(SmeltUnknown::String(smelt_key)) => smelt_key.to_string(), _ => return Ok(SmeltUnknown::Undefined) };";
        let mut get_arms = String::new();
        for (key, read, ty) in &readable {
            let erased_read = self.erase_rendered(read, *ty)?;
            get_arms.push_str(&format!("{key:?} => {}, ", erased_read.delimited()));
        }
        let mut set_arms = String::new();
        for (key, store, ty) in &writable {
            let value = self.extract_rendered(
                &RustExpr::path("smelt_static_value"),
                *ty,
                &self.render_scope(),
            )?;
            let store_text = match store {
                StaticStore::Global(global) => self.global_store_text(*global, &value),
                StaticStore::Inherited(field) => format!(
                    "let _ = {}",
                    crate::classes::inherited_static_write_text(
                        self.mir,
                        self.context,
                        field,
                        value.delimited(),
                    )
                    .ok_or_else(|| EmitError::new("inherited static has no setter"))?
                ),
            };
            set_arms.push_str(&format!("{key:?} => {{ {store_text}; true }}, "));
        }
        entries.push(self.carrier_format(carrier, format_args!(
            "(\"__smelt_method:{get_hook}\".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {{ {key_text} Ok(match smelt_static_key.as_str() {{ {get_arms}_ => SmeltUnknown::Undefined }}) }})))",
            get_hook = smelt_stdlib::runtime_symbols::markers::SMELT_STATIC_GET
        )));
        entries.push(self.carrier_format(carrier, format_args!(
            "(\"__smelt_method:{set_hook}\".to_owned(), SmeltUnknown::Function(::std::rc::Rc::new(move |smelt_args: Vec<SmeltUnknown>| {{ {key_text} let smelt_static_value = smelt_args.into_iter().nth(1).unwrap_or(SmeltUnknown::Undefined); let _ = &smelt_static_value; Ok(SmeltUnknown::Bool(match smelt_static_key.as_str() {{ {set_arms}_ => false }})) }})))",
            set_hook = smelt_stdlib::runtime_symbols::markers::SMELT_STATIC_SET
        )));
        Ok(entries)
    }

    /// Render JavaScript `value instanceof target` for a runtime constructor.
    ///
    /// Unlike [`FunctionEmitter::instance_of_expr`], whose target is a class
    /// name known at compile time, the target here is a value: the answer is a
    /// prototype-chain walk, so both operands are erased and handed to the
    /// runtime predicate.
    pub(super) fn instance_of_value(
        &self,
        value: &Operand,
        target: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let value_text = self.erase(value)?;
        let target_text = self.erase(target)?;
        Ok(RustExpr::chain(format!(
            "smelt_instance_of_value({value_text}, {target_text})",
            value_text = value_text.looked_at().delimited(),
            target_text = target_text.looked_at().delimited()
        )))
    }
}

/// Where a write through the class value stores a static field.
enum StaticStore {
    /// A static the class declares: its live global.
    Global(u32),
    /// A static the class inherits: its setter.
    Inherited(smelt_mir::MirStaticField),
}
