//! `instanceof`: user classes, host classes and their markers, erased values and
//! host overrides.

use super::call::RenderedCall;
use super::*;
use crate::rust::RustExpr;
use crate::structural_views::instance_of::{Tested, test_text};
use smelt_hir::UnknownKind;

/// One union arm that can hold an instance of the class a test names.
struct InstanceArm {
    /// The arm's pattern, binding `smelt_instance` for `test`.
    pattern: String,
    /// What the value it holds has to answer, when its type does not settle it.
    test: Option<String>,
}

/// The test of whether `value` holds one of `arms`.
fn instance_arms_check(value: &RustExpr, arms: &[InstanceArm]) -> String {
    let looked_at = value.looked_at();
    let text = looked_at.delimited();
    if arms.is_empty() {
        return "false".to_owned();
    }
    if arms.iter().all(|arm| arm.test.is_none()) {
        let patterns: Vec<&str> = arms.iter().map(|arm| arm.pattern.as_str()).collect();
        return format!("matches!({text}, {})", patterns.join(" | "));
    }
    let tests: Vec<String> = arms
        .iter()
        .map(|arm| {
            let answer = arm.test.as_deref().unwrap_or("true");
            format!("{} => {answer}", arm.pattern)
        })
        .collect();
    format!("match {text} {{ {}, _ => false }}", tests.join(", "))
}

impl FunctionEmitter<'_> {
    /// Whether an `instanceof` operand's identity is a RUNTIME fact.
    ///
    /// True for the erased shapes — `unknown`, an unscoped type parameter, a
    /// union, an optional — whose storage does not settle which class the value
    /// belongs to, so the answer has to come from an identity marker on the
    /// value itself. False for concrete storage, where the type settles it.
    ///
    /// Shared by the per-class arms and by the marker probe they fall through
    /// to, so an arm cannot decline an operand the probe would have answered.
    fn instanceof_operand_is_dynamic(&self, value_ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(value_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Optional(..))
        )
    }

    /// Emit a class-instance test.
    ///
    /// Smelt keeps this as an MIR rvalue instead of folding it in the
    /// TypeScript frontend, and codegen picks the check from the operand's
    /// storage. A concrete operand answers from its static type. An erased
    /// operand (see `instanceof_operand_is_dynamic`) answers at runtime from
    /// the identity markers on the value (`__smelt_error`, the
    /// `host_instance_markers` probe, ...). A host constructor the crate
    /// reassigns answers by reading its override slot. In every case the
    /// operand has already been evaluated by MIR lowering.
    ///
    /// No absent value is an instance of anything, so `T | null | undefined`,
    /// held as an option in an option, is asked about the inner one.
    pub(super) fn instance_of_expr(
        &self,
        operand: &Operand,
        class: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let mut value_ty = self.operand_ty(operand)?;
        // Only the erased copy of a type parameter's value knows its class.
        if let Some(copy) = self.lifted_param_copy(operand)? {
            return self.single_absence_instance_of_expr(
                &copy,
                self.type_id(Type::Unknown)?,
                class,
            );
        }
        let present = smelt_hir::type_normalize::peel_optional(&self.mir.types, value_ty).0;
        let is_view = matches!(self.mir.types.get(present), Some(Type::Class { name, .. })
            if self.context.structural_views().is_target(*name));
        // The class of an object behind a view is asked without another handle on it.
        let mut value = if is_view {
            self.operand_borrow_expr(operand)?
        } else {
            self.operand_expr(operand)?
        };
        let mut around = Vec::new();
        while let Some(&Type::Optional(inner, _)) = self.mir.types.get(value_ty)
            && matches!(self.mir.types.get(inner), Some(Type::Optional(..)))
        {
            value_ty = inner;
            around.push(value.read_in_place());
            value = RustExpr::reference("smelt_inner");
        }
        let check = self.single_absence_instance_of_expr(&value, value_ty, class)?;
        Ok(around.into_iter().rev().fold(check, |inner, outer| {
            outer.postfix(format!(
                ".as_ref().is_some_and(|smelt_inner| {})",
                inner.delimited()
            ))
        }))
    }

    /// [`Self::instance_of_expr`] for a value with at most one optional layer.
    pub(super) fn single_absence_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<RustExpr, EmitError> {
        // Which class an error is of belongs to the value, not to its type.
        if self.is_object_handle_type(value_ty) {
            return self.single_absence_instance_of_expr(
                &RustExpr::reference(value.postfix(".value()").into_string()),
                self.type_id(Type::Unknown)?,
                class,
            );
        }
        let class_name = self.symbol_name(class)?;
        if let Some(check) = self.union_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        if let Some(check) = self.viewed_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        if let Some(check) = self.root_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        // An optional of exactly this class: present means an instance, and an
        // absent value is `false` (`undefined instanceof Date`).
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(value_ty)
            && matches!(self.mir.types.get(*inner), Some(Type::Class { name, .. }) if *name == class)
        {
            return Ok(value.read_in_place().postfix(".is_some()"));
        }
        if let Some(check) = self.present_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        // A host constructor this crate REASSIGNS (`globalThis.File = class File
        // extends Blob {}`) lives in an override slot, and `instanceof` reads the
        // binding — so the check has to read the slot too. The static marker
        // probe below answers for the native builtin only, which made
        // `new File(...) instanceof File` false for exactly the override the
        // crate had just installed. Every other spelling of "is the global
        // present / what does it construct" already goes through the slot.
        if let Some(check) = self.host_override_instance_of_expr(value, value_ty, class_name)? {
            return Ok(check);
        }
        // A class the program declares is its own class, whatever host class
        // its name spells: answered by the class hierarchy, or by the erased
        // instance's class marker.
        if self.mir.has_class(class) {
            return self.declared_class_instance_of_expr(value, value_ty, class);
        }
        // One list of builtin error classes, shared with the erasure that stamps
        // `__smelt_error` for a user class whose base chain reaches one
        // (`host_base_markers`), so the probe and the marker cannot disagree.
        if smelt_stdlib::is_error_class_name(class_name)
            && (self.instanceof_operand_is_dynamic(value_ty)
                || self.erased_slot_may_hold(value_ty, class))
        {
            // `Error` is the base class, so ANY error marker satisfies it. A
            // subclass must match the class name the marker records:
            // `new Error('x') instanceof AggregateError` is `false`, and es-toolkit
            // `clone` branches on exactly that.
            //
            // This models the one level of the built-in hierarchy that exists:
            // every built-in error derives directly from `Error`, so a subclass
            // check is an equality test on the recorded name. A USER class
            // `extends Error` resolves through the class path while it is still
            // typed; once it has crossed an erasure seam into a `SmeltUnknown`
            // (which is exactly what a predicate like `isError(value: unknown)`
            // does) only the markers survive, so its erasure stamps
            // `__smelt_error` with the nearest builtin error base's name — see
            // `host_base_markers` — and answers these same probes.
            let marker_probe = if smelt_stdlib::instance_of_rule(class_name)
                == Some(smelt_stdlib::InstanceOfRule::Error)
            {
                std::iter::once(SMELT_ERROR)
                    .chain(smelt_stdlib::host_markers_extending(class_name))
                    .map(|marker| format!("smelt_value.contains_key(\"{marker}\")"))
                    .collect::<Vec<_>>()
                    .join(" || ")
            } else {
                self.carrier_format(self.carrier()?, format_args!(
                    "matches!(smelt_value.get(\"{SMELT_ERROR}\"), Some(SmeltUnknown::String(smelt_error_class)) if smelt_error_class == {class_name:?})"
                ))
            };
            if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "matches!({value_text}, Some(SmeltUnknown::Object(smelt_value)) if {marker_probe})", value_text = value.looked_at().delimited()
                ))));
            }
            return Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "matches!({value_text}, SmeltUnknown::Object(smelt_value) if {marker_probe})",
                    value_text = value.looked_at().delimited()
                ),
            )));
        }
        // An instance of a class that extends `Map` or `Set` is one too: its
        // class says so, not its storage. An erased operand may be either.
        let by_class = self.extends_container_check(value, value_ty, class_name)?;
        if let Some(check) = &by_class
            && matches!(self.mir.types.get(value_ty), Some(Type::Class { .. }))
        {
            return Ok(check.clone());
        }
        // A concrete source `Map`/`Set` is unconditionally an instance of its own
        // class, and any OTHER concrete operand carries no such identity. Those
        // are static answers about storage, which is why the two keep an arm; the
        // dynamic case falls through to the shared marker probe below, where
        // `__smelt_map` / `__smelt_set` answer it like any other identity marker.
        // A typed `Map`/`Set` store is a `WeakMap`/`WeakSet` when it was built
        // by `new WeakMap()`/`new WeakSet()` (the runtime's `weak` flag): it
        // is an instance of exactly one of the two classes.
        if let Some(check) = self.keyed_collection_instance_of_expr(value, value_ty, class_name)? {
            return Ok(check);
        }
        if matches!(
            smelt_stdlib::instance_of_rule(class_name),
            Some(smelt_stdlib::InstanceOfRule::Map | smelt_stdlib::InstanceOfRule::Set)
        ) && !self.instanceof_operand_is_dynamic(value_ty)
            && !matches!(self.mir.types.get(value_ty), Some(Type::Class { .. }))
        {
            return Ok(RustExpr::path("false"));
        }
        if by_class.is_none() {
            return self.host_instance_of_expr(value, class, value_ty, class_name);
        }
        // Both tests read the operand, which is evaluated once.
        let operand = RustExpr::path("smelt_operand");
        let by_storage = self.host_instance_of_expr(&operand, class, value_ty, class_name)?;
        let Some(check) = self.extends_container_check(&operand, value_ty, class_name)? else {
            return Ok(by_storage);
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_operand = {}; {} || {} }}",
            value.borrowed_value().delimited(),
            by_storage.delimited(),
            check.delimited()
        )))
    }

    /// `value instanceof C` for a handle of a view, which the object behind it
    /// answers ([`crate::structural_views::instance_of`]). `None` for any other
    /// value, and where no object behind the view passes.
    fn viewed_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(&Type::Class { name, .. }) = self.mir.types.get(value_ty) else {
            return Ok(None);
        };
        if !self.context.structural_views().is_target(name) {
            return Ok(None);
        }
        let is_instance = |held| self.class_extends_or_equals(held, class);
        let tested = if self.symbol_name(class)? == "Function" && !self.mir.has_class(class) {
            Tested::Function
        } else {
            Tested::Instance(&is_instance)
        };
        let handle = value.tight();
        let test = test_text(self.mir, self.context, (handle.as_ref(), name), tested)?;
        Ok(test.map(RustExpr::atom))
    }

    /// `value instanceof Object` and `value instanceof Function`, the two classes
    /// every function and every object has at the root of its prototype chain;
    /// `None` for another class.
    ///
    /// A type that is no erased one settles both: a function is an instance of
    /// the two, any other object of `Object` alone, a primitive of none.
    fn root_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let class_name = self.symbol_name(class)?;
        let kind = self.mir.types.get(value_ty).and_then(Type::runtime_kind);
        if !matches!(class_name, "Object" | "Function") || self.mir.has_class(class) {
            // A function is an instance of no other class, a primitive of none.
            let is_no_instance = kind.is_some_and(|held| {
                !matches!(
                    held,
                    UnknownKind::Object | UnknownKind::Array | UnknownKind::Promise
                )
            });
            return Ok(is_no_instance.then(|| RustExpr::path("false")));
        }
        if let Some(&Type::Optional(payload, _)) = self.mir.types.get(value_ty) {
            let held = RustExpr::path("smelt_value");
            let check = self.single_absence_instance_of_expr(&held, payload, class)?;
            return Ok(Some(match check.as_str() {
                "true" => value.read_in_place().postfix(".is_some()"),
                "false" => check,
                _ => value.read_in_place().postfix(format!(
                    ".as_ref().is_some_and(|smelt_value| {})",
                    check.delimited()
                )),
            }));
        }
        let is_erased_class = self.is_erased_class_type(value_ty);
        let is_function = kind == Some(UnknownKind::Function)
            || self.callable_interface_call_field_ty(value_ty).is_some()
            || self.is_host_constructor_type(value_ty);
        let is_object = matches!(
            kind,
            Some(UnknownKind::Object | UnknownKind::Array | UnknownKind::Promise)
        );
        let settled = if is_function || (class_name == "Object" && is_object) {
            Some(true)
        } else if is_erased_class || kind.is_none() {
            None
        } else {
            Some(false)
        };
        if let Some(answer) = settled {
            return Ok(Some(RustExpr::path(if answer { "true" } else { "false" })));
        }
        if matches!(
            self.mir.types.get(value_ty),
            Some(Type::None(_) | Type::PropKey)
        ) {
            return Ok(Some(RustExpr::path("false")));
        }
        let erased = self.erase_rendered(&value.cloned_value(), value_ty)?;
        if class_name == "Function" {
            return self
                .tag_check_raw(&erased, UnknownKind::Function)
                .map(|check| Some(RustExpr::atom(check)));
        }
        Ok(Some(RustExpr::chain(format!(
            "smelt_instance_of_object(&{})",
            erased.tight()
        ))))
    }

    /// Whether a value of type `ty` is a host's constructor (`Date` read as a
    /// value), a function.
    fn is_host_constructor_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if self.mir.symbols.get(*name) == Some(smelt_stdlib::HOST_CONSTRUCTOR_CLASS_NAME)
        )
    }

    /// `value instanceof C` for a value that may be absent and whose type,
    /// when it is present, settles how the class is asked: absent is `false`,
    /// present is the answer of the value alone. `None` for an operand that is
    /// always there and for one whose class only its own marker names.
    fn present_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(&Type::Optional(payload, _)) = self.mir.types.get(value_ty) else {
            return Ok(None);
        };
        if self.instanceof_operand_is_dynamic(payload) || self.is_erased_class_type(payload) {
            return Ok(None);
        }
        let held = RustExpr::path("smelt_value");
        let check = self.single_absence_instance_of_expr(&held, payload, class)?;
        Ok(Some(match check.as_str() {
            "true" => value.read_in_place().postfix(".is_some()"),
            "false" => check,
            _ => value.postfix(format!(
                ".as_ref().is_some_and(|smelt_value| {})",
                check.delimited()
            )),
        }))
    }

    /// `value instanceof C` for a generated union, or an optional one: an arm
    /// answers as a value of its type alone does, so a class is known here as
    /// soon as it is known there. An absent value matches no arm. `None` for a
    /// type that is no generated union.
    fn union_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (union_ty, optional) = match self.mir.types.get(value_ty) {
            Some(&Type::Optional(payload, _)) => (payload, true),
            _ => (value_ty, false),
        };
        let Some(members) = self.concrete_union_members(union_ty) else {
            return Ok(None);
        };
        let union_enum_name = self.union_name(union_ty);
        let mut arms = Vec::new();
        for (index, member) in members.iter().enumerate() {
            // The probes of an erased value read a `SmeltUnknown`.
            let held = RustExpr::path(match self.mir.types.get(*member) {
                Some(Type::TypeParam { .. }) => "smelt_instance.clone().into_smelt_unknown()",
                _ => "smelt_instance",
            });
            let check = self.single_absence_instance_of_expr(&held, *member, class)?;
            let (binding, test) = match check.as_str() {
                "false" => continue,
                "true" => ("_", None),
                test => ("smelt_instance", Some(test.to_owned())),
            };
            let arm = format!("{union_enum_name}::M{index}({binding})");
            arms.push(InstanceArm {
                pattern: if optional {
                    format!("Some({arm})")
                } else {
                    arm
                },
                test,
            });
        }
        Ok(Some(RustExpr::from(instance_arms_check(value, &arms))))
    }

    /// Whether a value typed as a class that is held erased (`Error`) may be an
    /// instance of `class`, which extends that class: `const e: Error = new
    /// TypeError()`. Its marker says so, not its type.
    fn erased_slot_may_hold(&self, value_ty: TypeId, class: Symbol) -> bool {
        self.is_erased_class_type(value_ty)
            && matches!(
                self.mir.types.get(value_ty),
                Some(Type::Class { name, .. })
                    if *name != class && self.class_extends_or_equals(class, *name)
            )
    }

    /// The class whose data Smelt holds in a type of its own, for the types that
    /// are no [`Type::Class`]: a `Promise` is a future, an `Array` a list or a
    /// tuple. The keyed collections say more than their type
    /// ([`Self::keyed_collection_instance_of_expr`]).
    fn storage_class(&self, value_ty: TypeId) -> Option<smelt_stdlib::InstanceOfRule> {
        let held = self.mir.types.get(value_ty)?;
        if matches!(held, Type::Future(_)) {
            Some(smelt_stdlib::InstanceOfRule::Promise)
        } else if matches!(held, Type::List(_) | Type::Tuple(_)) {
            Some(smelt_stdlib::InstanceOfRule::Array)
        } else {
            None
        }
    }

    /// `value instanceof C` for a typed keyed collection and `C` one of `Map`,
    /// `WeakMap`, `Set`, `WeakSet`; `None` for any other operand or class.
    ///
    /// `Map` and `WeakMap` share one store type (`SmeltJsMap`), as do `Set` and
    /// `WeakSet` (`SmeltJsSet`), and the store's `weak` flag tells them apart.
    /// A set of primitives (`SmeltPrimSet`) is never a `WeakSet`, whose members
    /// are objects. The other pair's class never matches.
    fn keyed_collection_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class_name: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (strong, weak, flagged) = match self.mir.types.get(value_ty) {
            Some(Type::JsMap(..)) => ("Map", "WeakMap", true),
            Some(Type::Set(item)) => (
                "Set",
                "WeakSet",
                self.set_container_name(*item) == "SmeltJsSet",
            ),
            _ => return Ok(None),
        };
        if !matches!(class_name, "Map" | "WeakMap" | "Set" | "WeakSet") {
            return Ok(None);
        }
        if class_name != strong && class_name != weak {
            return Ok(Some(RustExpr::path("false")));
        }
        if !flagged {
            return Ok(Some(RustExpr::path(if class_name == strong {
                "true"
            } else {
                "false"
            })));
        }
        let probe = format!("{value}.is_weak()", value = value.tight());
        Ok(Some(if class_name == weak {
            RustExpr::chain(probe)
        } else {
            RustExpr::loose(format!("!{probe}"))
        }))
    }

    /// `instanceof` against host classes, then user classes.
    fn host_instance_of_expr(
        &self,
        value: &RustExpr,
        class: Symbol,
        value_ty: TypeId,
        class_name: &str,
    ) -> Result<RustExpr, EmitError> {
        if let Some(own) = self.storage_class(value_ty) {
            let is_own = smelt_stdlib::instance_of_rule(class_name) == Some(own);
            return Ok(RustExpr::path(if is_own { "true" } else { "false" }));
        }
        // A CONCRETE family value answers from its own type, before the erased
        // marker probes below, which would be handed a `SmeltTypedArray` /
        // `SmeltArrayBuffer` where they expect a `SmeltUnknown`.
        if let Some(check) = self.typed_array_instance_of_expr(value, value_ty, class_name)? {
            return Ok(check);
        }
        if smelt_stdlib::instance_of_rule(class_name)
            == Some(smelt_stdlib::InstanceOfRule::ArrayBuffer)
            && matches!(
                self.mir.types.get(value_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Optional(..))
            )
        {
            if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "matches!({value_text}, Some(SmeltUnknown::Object(smelt_value)) if smelt_value.contains_key(\"{SMELT_ARRAYBUFFER}\"))", value_text = value.looked_at().delimited()
                ))));
            }
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "matches!({value_text}, SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"{SMELT_ARRAYBUFFER}\"))", value_text = value.looked_at().delimited()
            ))));
        }
        // A CONCRETE blob answers both spellings statically: it always is a
        // `Blob`, and it is a `File` exactly when its optional name is present
        // (the two share one Rust type — see `smelt-runtime`'s `blob.rs`). Without these arms
        // the marker probe below would be handed a `SmeltBlob` where it expects
        // a `SmeltUnknown`.
        if smelt_stdlib::typescript_stdlib_class(class_name)
            .is_some_and(smelt_stdlib::StdlibClass::is_blob_runtime_type)
            && self.is_blob_class_type(value_ty)?
        {
            if smelt_stdlib::instance_of_rule(class_name)
                == Some(smelt_stdlib::InstanceOfRule::File)
            {
                return Ok(value.postfix(".is_file()"));
            }
            return Ok(RustExpr::path("true"));
        }
        if smelt_stdlib::instance_of_rule(class_name) == Some(smelt_stdlib::InstanceOfRule::Blob)
            && matches!(
                self.mir.types.get(value_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Optional(..))
            )
        {
            if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "matches!({value_text}, Some(SmeltUnknown::Object(smelt_value)) if smelt_value.contains_key(\"{SMELT_BLOB}\"))", value_text = value.looked_at().delimited()
                ))));
            }
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "matches!({value_text}, SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"{SMELT_BLOB}\"))", value_text = value.looked_at().delimited()
            ))));
        }
        if smelt_stdlib::instance_of_rule(class_name) == Some(smelt_stdlib::InstanceOfRule::Number)
            && matches!(
                self.mir.types.get(value_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Optional(..))
            )
        {
            if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                    "matches!({value_text}, Some(SmeltUnknown::Object(smelt_value)) if smelt_value.contains_key(\"{SMELT_NUMBER}\"))", value_text = value.looked_at().delimited()
                ))));
            }
            return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "matches!({value_text}, SmeltUnknown::Object(smelt_value) if smelt_value.contains_key(\"{SMELT_NUMBER}\"))", value_text = value.looked_at().delimited()
            ))));
        }
        if smelt_stdlib::instance_of_rule(class_name) == Some(smelt_stdlib::InstanceOfRule::Promise)
            && matches!(
                self.mir.types.get(value_ty),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Optional(..))
            )
        {
            if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                return Ok(RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "matches!({value_text}, Some(SmeltUnknown::Promise(_)))",
                        value_text = value.looked_at().delimited()
                    ),
                )));
            }
            return Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "matches!({value_text}, SmeltUnknown::Promise(_))",
                    value_text = value.looked_at().delimited()
                ),
            )));
        }
        // Marker-only host builtins (WeakMap/WeakSet/DataView/SharedArrayBuffer/
        // File) erase to records carrying a dedicated identity marker (see
        // `marker_only_builtin_constructor_expression` in the frontend). They
        // are recognized by that marker: a dynamic or erased-class
        // value resolves `instanceof X` through its marker key.
        // Boxed primitive wrappers (`Boolean`/`String`) share the same marker
        // recognition path: a primitive `true`/`"a"` erases to `SmeltUnknown::Bool`
        // / `SmeltUnknown::String` (never an `Object`), so the marker check is the
        // correct `false`, while a boxed wrapper object carrying the dedicated
        // marker resolves to `true`.
        // Every modeled host object and boxed primitive wrapper — including the
        // abort classes, whose typed handle holds such a record — resolves its marker
        // through the shared `smelt_stdlib::host_object` registry, so this `instanceof` path
        // cannot drift from the frontend construction path or the runtime for-in
        // filter. (`ArrayBuffer`/`Blob`/`Number` are already handled by dedicated
        // branches above; sourcing them here too is harmless since those
        // short-circuit first.)
        // The shared identity probe. `host_instance_markers` answers for every
        // class whose identity survives erasure — the host-object registry and
        // the subsystem-owned markers alike — so this one arm replaces what used
        // to be a separate `if class_name == ".."` block per class, and a class
        // that gains a marker is answered here without touching this function.
        if let Some(markers) = host_instance_markers(class_name) {
            if self.instanceof_operand_is_dynamic(value_ty) || self.is_erased_class_type(value_ty) {
                let probe = markers
                    .iter()
                    .map(|marker| format!("smelt_value.contains_key(\"{marker}\")"))
                    .collect::<Vec<_>>()
                    .join(" || ");
                if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
                    return Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                        "matches!({value_text}, Some(SmeltUnknown::Object(smelt_value)) if {probe})", value_text = value.looked_at().delimited()
                    ))));
                }
                return Ok(RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "matches!({value_text}, SmeltUnknown::Object(smelt_value) if {probe})",
                        value_text = value.looked_at().delimited()
                    ),
                )));
            }
        }
        // A class that is a value (`typeof Base`) is of one declaration, which the type
        // of its statics tells.
        if self.is_statics_frame_class(class)
            && matches!(self.mir.types.get(value_ty), Some(Type::Unknown))
        {
            let statics = self.type_rust_name(class)?;
            return Ok(RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "matches!({value_text}, SmeltUnknown::Object(smelt_value) if smelt_value.smelt_origin::<{statics}>().is_some())",
                    value_text = value.looked_at().delimited()
                ),
            )));
        }
        if let Some(check) = self.tagged_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        // Nothing above recognized the pair. For a CONCRETE operand that is a
        // real static answer: the class hierarchy settles whether the operand's
        // class is or extends the target.
        if let Some(Type::Class { name, .. }) = self.mir.types.get(value_ty) {
            return Ok(RustExpr::from(
                self.class_extends_or_equals(*name, class).to_string(),
            ));
        }
        // For a DYNAMIC operand it is not, and round 10 made that a blocker
        // rather than a `false` fold, because folding silently deleted the
        // branch: `const x: unknown = new TextEncoder(); if (x instanceof
        // TextEncoder)` became `if false` with no diagnostic.
        //
        // Every modeled class carries an identity marker and erases through
        // its own adapter, so the probe above answers all of them. The blocker is
        // the honest answer for a target that is modeled but has no marker, the
        // state a NEW modeled class starts in before its erasure adapter is
        // written, and makes that omission a build error instead of a deleted
        // branch.
        if self.instanceof_operand_is_dynamic(value_ty)
            && smelt_stdlib::typescript_stdlib_class(class_name).is_some()
        {
            return Err(EmitError::new(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "`instanceof {class_name}` on a dynamically-typed value is not modeled: \
                 `{class_name}` values carry no identity marker on an erased value, so the \
                 check cannot be answered at runtime. A modeled class needs a host-object \
                 registry marker and an `IntoSmeltUnknown` that stamps it."
                ),
            )));
        }
        if let Some(check) = self.erased_user_class_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        Ok(RustExpr::path("false"))
    }

    /// `value instanceof C` for a class `C` the program declares.
    pub(super) fn declared_class_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<RustExpr, EmitError> {
        if let Some(check) = self.tagged_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        if let Some(Type::Class { name, .. }) = self.mir.types.get(value_ty)
            && !(self.is_erased_class_type(value_ty) && self.class_extends_or_equals(class, *name))
        {
            return Ok(RustExpr::from(
                self.class_extends_or_equals(*name, class).to_string(),
            ));
        }
        if let Some(check) = self.erased_user_class_instance_of_expr(value, value_ty, class)? {
            return Ok(check);
        }
        Ok(RustExpr::path("false"))
    }

    /// Answer `value instanceof Sub` for a value statically typed as a STRICT
    /// ancestor `Base` of `Sub`.
    ///
    /// The static type cannot settle it: a `Base` slot holds any instance of
    /// `Base` or of a subclass (`function f(): Base { return new Sub(); }`).
    /// The instance's runtime class tag does (`crate::class_identity`), so the
    /// check compares it with `Sub` and every class extending `Sub`. Answers
    /// `None` when the pair is static (the operand's class is or extends the
    /// target, or the two are unrelated) or the class carries no tag.
    fn tagged_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(value_ty) else {
            return Ok(None);
        };
        let static_class = *name;
        let Some(check) = self.tagged_instance_check(static_class, class) else {
            return Ok(None);
        };
        Ok(Some(RustExpr::atom(check(&value.read_in_place().tight()))))
    }

    /// The test of whether an instance held at `static_class`, given as a place
    /// expression, is one of its strict subclass `class`; `None` where the two
    /// classes settle it or the instance names no class of its own
    /// ([`Self::tagged_instance_of_expr`]).
    pub(super) fn tagged_instance_check(
        &self,
        static_class: Symbol,
        class: Symbol,
    ) -> Option<impl Fn(&str) -> String> {
        // A polymorphic handle's cell IS an instance of the constructed
        // class, which names itself (`crate::class_polymorphism`); a value
        // hierarchy carries the tag field instead (`crate::class_identity`).
        let polymorphic = self.context.is_polymorphic_class(static_class);
        // The target may be a subclass of the static class, or (with several
        // bases) unrelated to it yet share a descendant with it.
        let may_hold_target = self.class_extends_or_equals(class, static_class)
            || self.mir.classes.iter().any(|candidate| {
                self.class_extends_or_equals(candidate.name, class)
                    && self.class_extends_or_equals(candidate.name, static_class)
            });
        if !(polymorphic || self.context.carries_class_identity(static_class))
            || self.class_extends_or_equals(static_class, class)
            || !may_hold_target
        {
            return None;
        }
        let accepted =
            crate::class_identity::identity_literals_extending(self.mir, class).join(" | ");
        let by_reference = self.context.is_reference_class(static_class);
        let field = crate::class_identity::CLASS_IDENTITY_FIELD;
        Some(move |base: &str| {
            let tag = if polymorphic {
                Self::polymorphic_class_name_expr(base)
            } else if by_reference {
                format!("{base}.0.borrow().{field}")
            } else {
                format!("{base}.{field}")
            };
            format!("matches!({tag}, {accepted})")
        })
    }

    /// Answer `value instanceof C` for an ERASED operand and a source class `C`.
    ///
    /// A class instance that crosses an erasure seam keeps its provenance in
    /// the hidden `__smelt_class` marker (stamped with the class's tag by
    /// the struct erasure), so the check is a runtime probe of that marker
    /// against every generated class that is `C` or extends it. Folding it to
    /// `false` instead silently deleted the branch: a caught
    /// `class UnsupportedPathError extends Error {}` value — a `catch` binding is
    /// always erased — never answered `instanceof UnsupportedPathError`.
    ///
    /// Answers `None` for a target that is not a generated class, and for an
    /// operand whose Rust value is not a `SmeltUnknown` (or an optional one),
    /// so the caller keeps its existing answer.
    fn erased_user_class_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.mir.has_class(class) {
            return Ok(None);
        }
        let optional = match self.mir.types.get(value_ty) {
            Some(Type::Unknown | Type::TypeParam { .. }) => false,
            Some(Type::Union(_)) if self.concrete_union_members(value_ty).is_none() => false,
            // A host class (`Error`) whose slot holds the erased instance.
            Some(Type::Class { .. }) if self.is_erased_class_type(value_ty) => false,
            Some(Type::Optional(inner, _))
                if matches!(self.mir.types.get(*inner), Some(Type::Unknown))
                    || self.is_erased_class_type(*inner) =>
            {
                true
            }
            _ => return Ok(None),
        };
        let mut names = Vec::new();
        for item in &self.mir.classes {
            if self.class_extends_or_equals(item.name, class) {
                let name = crate::class_identity::identity_literal(self.mir, item.name);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let probe = self.carrier_format(self.carrier()?, format_args!(
            "matches!(smelt_value.get(\"{SMELT_CLASS}\"), Some(SmeltUnknown::String(smelt_class_name)) if {})",
            names.iter().map(|name| format!("smelt_class_name.eq_str({name})")).collect::<Vec<_>>().join(" || ")
        ));
        Ok(Some(if optional {
            RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "matches!({value_text}, Some(SmeltUnknown::Object(smelt_value)) if {probe})",
                    value_text = value.looked_at().delimited()
                ),
            ))
        } else {
            RustExpr::atom(self.carrier_format(
                self.carrier()?,
                format_args!(
                    "matches!({value_text}, SmeltUnknown::Object(smelt_value) if {probe})",
                    value_text = value.looked_at().delimited()
                ),
            ))
        }))
    }

    /// The callable field that holds `method` in the representation of a
    /// `receiver_ty`, and its type; `None` where the method is an inherent one, or
    /// answers a value that the field of a base's `void` method loses.
    pub(super) fn method_field(
        &self,
        receiver_ty: TypeId,
        method: Symbol,
    ) -> Option<(MirField, &smelt_hir::FunctionType)> {
        let field = self
            .structural_record_fields(receiver_ty)?
            .into_iter()
            .find(|field| field.name == method)?;
        let Some(Type::Function(function)) = self.mir.types.get(field.ty) else {
            return None;
        };
        let is_nothing = |ty| self.mir.types.get(ty) == Some(&Type::UNDEFINED);
        if let Some(Type::Class { name, .. }) = self.mir.types.get(receiver_ty)
            && let level = self.nested_slot_level(*name, method).unwrap_or(*name)
            && let Some(class) = crate::classes::find_class(self.mir, level)
            && let Some(stored) = self.class_layout(class).field(method)
            && let Some(Type::Function(slot)) = self.mir.types.get(stored.ty)
            && is_nothing(slot.return_ty)
            && let Some(own) = self.declared_method(*name, method)
            && (own.is_async || !is_nothing(own.return_ty))
        {
            return None;
        }
        Some((field, function))
    }

    /// Render a method call through a stored callable field when the receiver's
    /// concrete Rust representation carries virtual method slots as fields.
    ///
    /// Abstract/base TypeScript methods such as `Setter.validate(...)` can be
    /// represented by generated struct fields so subclass instances can be
    /// converted back to the base shape without losing overrides. In that ABI,
    /// `receiver.method(args)` must call `receiver.method` as a function field
    /// instead of the base inherent method.
    pub(super) fn call_virtual_function_field_expr(
        &self,
        receiver: &Operand,
        method: Symbol,
        args: &[Operand],
    ) -> Result<Option<RustExpr>, EmitError> {
        let receiver_ty = self.operand_ty(receiver)?;
        let Some((field, function)) = self.method_field(receiver_ty, method) else {
            return Ok(None);
        };

        // The function-valued FIELD of the method's symbol, spelled as that
        // struct declares it (a field, not the method's planned name).
        let method_name = self.context.names().field(self.mir, field.name);
        // The slot is called as its declaration spells it: `&K` for a bare type
        // parameter, whatever `K` is at this receiver.
        let slot = if let Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)) =
            receiver
        {
            Some(Operand::Copy(Place::Field {
                base: *base,
                field: method,
            }))
        } else {
            None
        };
        let declared_params = slot
            .as_ref()
            .and_then(|callee| self.class_field_declared_function_type(callee))
            .map(|declared| declared.params);
        let rendered_args = self.indirect_call_args_text_with_abi(
            function,
            args,
            declared_params.as_deref(),
            slot.as_ref(),
        )?;
        // A reference class keeps its declared fields inside the shared cell, so
        // the callable field is read through `.0.borrow()` exactly as
        // `place_expr` reads any other declared field of one. Without this the
        // call named a field the handle newtype does not have (E0609). The
        // `.clone()` on the read is what ends the borrow guard before the call
        // runs, which matters here more than anywhere: the closure being called
        // is precisely the one that borrows the same cell to mutate the
        // instance.
        let call = if self.is_reference_class_type(receiver_ty) {
            // The `Ref` guard from `.0.borrow()` lives to the end of the
            // enclosing statement, and the callable being read is typically the
            // class-field arrow that mutates that very cell ("already
            // borrowed"). Bind it first so the guard drops before the call.
            RustExpr::atom(format!(
                "{{ let smelt_callable = {receiver_text}.0.borrow().{method_name}.clone(); (smelt_callable)({rendered_args}) }}",
                receiver_text = self.operand_expr(receiver)?.tight()
            ))
        } else {
            let read = self
                .operand_borrow_expr(receiver)?
                .part(method_name)
                .cloned_value();
            let called = match &slot {
                Some(callee) => self.called_in_place(callee, args, read),
                None => read,
            };
            RustExpr::atom(format!("({})({rendered_args})", called.delimited()))
        };
        if self.function_value_call_is_fallible(function) {
            Ok(Some(RustExpr::atom(format!(
                "{call}?",
                call = call.tight()
            ))))
        } else {
            Ok(Some(call))
        }
    }

    /// Slot-aware `instanceof` for a host name this crate reassigns.
    ///
    /// Returns `None` when the class has no override slot in this crate, no
    /// identity marker to recognize its native records by, or a statically
    /// concrete operand that the ordinary class path answers — leaving every
    /// other case exactly as it was.
    fn host_override_instance_of_expr(
        &self,
        value: &RustExpr,
        value_ty: TypeId,
        class_name: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !crate::stdlib::host_override_slot_names(self.mir)
            .iter()
            .any(|(_, name)| name == class_name)
        {
            return Ok(None);
        }
        let Some(markers) = host_instance_markers(class_name) else {
            return Ok(None);
        };
        let value_is_dynamic = matches!(
            self.mir.types.get(value_ty),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_) | Type::Optional(..))
        );
        if !(value_is_dynamic || self.is_erased_class_type(value_ty)) {
            return Ok(None);
        }
        let probed = if matches!(self.mir.types.get(value_ty), Some(Type::Optional(..))) {
            self.carrier_format(
                self.carrier()?,
                format_args!(
                    "{value_text}.unwrap_or(SmeltUnknown::Undefined)",
                    value_text = value.cloned_value().tight()
                ),
            )
        } else {
            format!("{value_text}", value_text = value.cloned_value().tight())
        };
        let marker_list = markers
            .iter()
            .map(|marker| format!("\"{marker}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let slot = RustExpr::opaque(format!(
            "{prefix}{suffix}",
            prefix = smelt_stdlib::runtime_symbols::host_override::SLOT_PREFIX,
            suffix = crate::stdlib::host_override_slot_suffix(class_name),
        ));
        Ok(Some(RustExpr::chain(format!(
            "{slot}.with(|smelt_slot| smelt_host_override_instance_of(smelt_slot, &{probed}, &[{marker_list}]))",
            slot = slot.tight()
        ))))
    }

    /// `value instanceof <Name>` where the crate reassigns the host global
    /// `<Name>` (`InstanceOf { rebound: true }`): the binding is read first,
    /// and one that holds no constructor (`globalThis.File = undefined`)
    /// throws `TypeError` as JavaScript does; otherwise the ordinary check
    /// answers.
    pub(super) fn rebound_instance_of_call(
        &self,
        value: &Operand,
        class: Symbol,
    ) -> Result<RenderedCall, EmitError> {
        let check = self.instance_of_expr(value, class)?;
        let slot = format!(
            "{prefix}{suffix}",
            prefix = smelt_stdlib::runtime_symbols::host_override::SLOT_PREFIX,
            suffix = crate::stdlib::host_override_slot_suffix(self.symbol_name(class)?),
        );
        Ok(RenderedCall::propagating(RustExpr::chain(format!(
            "{slot}.with(smelt_host_override_require_constructor).map(|()| {check})",
            check = check.delimited()
        ))))
    }

    /// Return whether `source` is `target` or derives from it.
    ///
    /// Walks the declared base chain, which is how a statically typed
    /// `instanceof` between two generated classes is answered.
    pub(super) fn class_extends_or_equals(&self, source: Symbol, target: Symbol) -> bool {
        // Several bases: a class extends every class of its MRO.
        if self.mir.in_multiple_inheritance_hierarchy(source) {
            return self.mir.class_derives_from(source, target);
        }
        let mut current = source;
        loop {
            if current == target {
                return true;
            }
            let Some(class) = crate::classes::find_class(self.mir, current) else {
                break;
            };
            let Some(base) = class.base else {
                return false;
            };
            current = base;
        }
        // The chain left the program at a builtin (`class X extends
        // DOMException`), whose own ancestors are the registry's to answer.
        match (self.symbol_name(current), self.symbol_name(target)) {
            (Ok(builtin), Ok(ancestor)) => smelt_stdlib::builtin_class_extends(builtin, ancestor),
            _ => false,
        }
    }
}

/// The identity markers a `value instanceof <class>` probe must accept.
///
/// Usually one — the class's own registry marker. It is more than one where the
/// platform has a real subclass relation, which the registry already records in
/// `to_string_tag`: Node's `Buffer` *is* a `Uint8Array`, reports
/// `[object Uint8Array]`, and must satisfy `buf instanceof Uint8Array`. Deriving
/// the set from the tag keeps the subclass relation in the registry rather than
/// hard-coded at this call site, and returns `None` for names that are not
/// modeled host objects so the caller falls through to its class dispatch.
pub(super) fn host_instance_markers(class_name: &str) -> Option<Vec<&'static str>> {
    let markers = smelt_stdlib::HOST_OBJECTS
        .iter()
        .filter(|entry| entry.class_name == class_name || entry.to_string_tag == class_name)
        .map(|entry| entry.marker)
        .collect::<Vec<_>>();
    if !markers.is_empty() {
        return Some(markers);
    }
    // The markers owned by a SUBSYSTEM rather than by the host-object registry.
    //
    // `host_object_markers()` deliberately excludes these — the runtime tracks
    // dates, regexps, maps and sets through their own helpers, and the
    // `for...in` filter must not treat them as host records. But `instanceof`
    // asks a different question, and for that question they are no different
    // from a registry marker: the erasure stamps the key, so an erased value's
    // identity is recoverable from it.
    //
    // Naming them here rather than at four separate `if class_name == ".."`
    // arms is what lets ONE probe below serve every class. Each arm that
    // remains does so because it asks something OTHER than marker presence,
    // and says which.
    //
    // `AbortController`/`AbortSignal` are registry entries
    // (`HostObject::helper_backed_methods`), so the branch above answers for
    // them and their internal keys are hidden from `for...in` like every other
    // host record's.
    let subsystem = smelt_stdlib::subsystem_instance_marker(class_name)?;
    Some(vec![subsystem])
}
