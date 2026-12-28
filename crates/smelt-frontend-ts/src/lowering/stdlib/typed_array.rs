//! The concrete typed-array family: construction, members, and methods.
//!
//! The eleven view spellings and `ArrayBuffer` are
//! [`smelt_stdlib::StdlibClass::TypedArray`] / `ArrayBuffer` — two generated
//! Rust types — and the erased record is their BOUNDARY form, reached only
//! through `IntoSmeltUnknown` / `SmeltFromUnknown`.
//!
//! ## One class for eleven spellings
//!
//! `Type::Class { name }` keeps the source spelling, so `Int16Array` and
//! `Uint8Array` stay distinguishable in HIR; both resolve to the one stdlib
//! class, and the element KIND is selected at the construction site from that
//! name (see `typed_array_prelude::kind_expression`). The kind is a runtime
//! property of the value — `Object.prototype.toString.call(view)` reports it,
//! and reflective construction reads it back off an erased record — so making
//! it a Rust type parameter would force it to be erased at every boundary. The
//! registry, not a `matches!` here, decides which spellings are the family.
//!
//! ## `SharedArrayBuffer` and `DataView`
//!
//! Both are concrete too, and each in the shape its surface asks for.
//!
//! `SharedArrayBuffer` is the SAME class as `ArrayBuffer`: the two differ in
//! their `[object X]` tag, their `instanceof` answer and the growth members,
//! and in nothing about the bytes — so one Rust type carries a species flag
//! rather than a second copy of storage. The growable form
//! (`new SharedArrayBuffer(n, { maxByteLength })`, `grow`, `growable`) is not
//! modeled, and its members are absent rather than wrong.
//!
//! `DataView` is its own class, because its element kind is an argument of
//! every accessor instead of a property of the value: the same view answers
//! `getInt16(0)` and `getFloat64(0)`, and its byte ORDER is a parameter whose
//! default — big-endian — is the opposite of every typed array's. The widths
//! and signednesses are still the kind table's, reached by reversing the
//! window for a big-endian call, so there is one definition of each.
//!
//! One divergence is recorded rather than hidden: an OUT-OF-RANGE accessor is
//! a `RangeError` in JavaScript, and Smelt has no throwing rvalue yet (only
//! fallible CALLS carry an unwind edge), so it answers zero instead. See
//! `blocker-logs/hono-fetch-demand.md`.

use oxc::ast::ast::Expression;
use smelt_hir::{Body, ByteArrayOp, Expr, ExprKind, Type};
use smelt_stdlib::RuleId;

use crate::error::SmeltError;
use crate::lowering::ModuleBuilder;

impl ModuleBuilder<'_> {
    /// Lower `new <view>(..)` / `new ArrayBuffer(..)` to the concrete family.
    ///
    /// The node carries the source NAME and the arguments as written; codegen
    /// picks the constructor from the name (which half, which element kind) and
    /// from the argument types (a length, elements, shared storage, another
    /// view, or the erased boundary). Deciding that here would mean re-deriving
    /// the argument types the emitter already has.
    pub(in crate::lowering) fn typed_array_constructor_expression(
        &mut self,
        new_expr: &oxc::ast::ast::NewExpression<'_>,
        class_name: &str,
        body: &mut Body,
    ) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(new_expr.span.start, new_expr.span.end);
        let args = new_expr
            .arguments
            .iter()
            .map(|argument| self.argument(argument, body))
            .collect::<Result<Vec<_>, _>>()?;
        let ty = self.typed_array_class_type(class_name);
        let checked = self.typed_array_view_is_checked(class_name, &args, body);
        Ok(body.push_expr(Expr {
            kind: ExprKind::TypedArrayNew {
                class_name: class_name.to_owned(),
                args,
                checked,
            },
            ty,
            span,
        }))
    }

    /// Whether `new <class_name>(args)` re-views a buffer in a way JavaScript
    /// validates, so the construction can throw `RangeError`
    /// (`TypedArrayNew::checked`).
    ///
    /// Only an element view over storage is checked: an offset or a length
    /// argument means the storage spelling, and a lone `ArrayBuffer` argument
    /// is checked only at an element size above one byte, since its length
    /// must then be a multiple of that size. `ArrayBuffer` itself, a length,
    /// an element list and another view never throw this way; neither does an
    /// erased argument, whose spelling is the runtime's to decide.
    fn typed_array_view_is_checked(
        &self,
        class_name: &str,
        args: &[smelt_hir::ExprId],
        body: &Body,
    ) -> bool {
        let Some(element) = smelt_stdlib::typed_array_element(class_name) else {
            return false;
        };
        let lone_buffer = || {
            args.first().is_some_and(|arg| {
                self.is_modeled_class(
                    Self::expr_ty(body, *arg),
                    smelt_stdlib::StdlibClass::ArrayBuffer,
                )
            })
        };
        args.len() > 1 || (element.byte_width() > 1 && lone_buffer())
    }

    /// Return the family class type for a source spelling.
    pub(in crate::lowering) fn typed_array_class_type(
        &mut self,
        class_name: &str,
    ) -> smelt_hir::TypeId {
        let name = self.intern_type_name(class_name);
        self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        })
    }

    /// Whether `ty` is a typed array (a `Buffer` is one), which owns a property for each
    /// element beside its declared members.
    pub(in crate::lowering) fn is_typed_array_type(&self, ty: smelt_hir::TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. })
            if self.ctx.krate.symbols.get(*name)
                .is_some_and(|class| smelt_stdlib::typed_array_element(class).is_some()))
    }

    /// Return the modeled `ArrayBuffer` class type, which `.buffer` answers.
    pub(in crate::lowering) fn array_buffer_type(&mut self) -> smelt_hir::TypeId {
        self.typed_array_class_type("ArrayBuffer")
    }

    /// Return whether a lowered type is a `BigInt64Array` / `BigUint64Array`
    /// view, whose elements are bigints rather than numbers.
    pub(in crate::lowering) fn is_bigint_view_type(&self, ty: smelt_hir::TypeId) -> bool {
        if !self.is_modeled_class(ty, smelt_stdlib::StdlibClass::TypedArray) {
            return false;
        }
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.ctx
            .krate
            .symbols
            .get(*name)
            .and_then(smelt_stdlib::typed_array_element)
            .is_some_and(smelt_stdlib::TypedArrayElement::is_bigint)
    }

    /// Dispatch a `DataView` element accessor: `getInt16`, `setFloat64`, ...
    ///
    /// Registered in the builtin call-handler chain beside the typed-array
    /// methods, and declining for every other receiver: `getX`/`setX` are
    /// ordinary user method names, so the receiver's lowered type is what
    /// decides. Which accessor this is — the width, the signedness and the
    /// direction — is the REGISTRY's answer about the name, not a match here,
    /// so a name JavaScript does not define (`getUint8Clamped`) declines and
    /// falls through to the ordinary member path.
    pub(in crate::lowering) fn dispatch_data_view_accessor(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let member_name = member.property.name.as_str();
        if smelt_stdlib::typescript_method_rule(
            smelt_stdlib::TypeScriptReceiverKind::DataView,
            member_name,
        ) != Some(RuleId::TsDataViewAccess)
        {
            return Ok(None);
        }
        if let Some(hint) = self.receiver_class_hint(&member.object, body)
            && hint != smelt_stdlib::StdlibClass::DataView
        {
            return Ok(None);
        }
        let Some(receiver) = self.dispatched_receiver(&member.object, body)? else {
            return Ok(None);
        };
        if !self.is_modeled_class(
            Self::expr_ty(body, receiver),
            smelt_stdlib::StdlibClass::DataView,
        ) {
            return Ok(None);
        }
        let Some((write, element)) = smelt_stdlib::data_view_accessor(member_name) else {
            return Ok(None);
        };
        // A read takes an offset and an optional flag; a write takes a value
        // between them. Arguments past the accessor's own arity are dropped
        // after being lowered for their effects, as they are for every other
        // modeled member.
        let arity = if write { 3 } else { 2 };
        let args = call
            .arguments
            .iter()
            .take(arity)
            .map(|argument| self.argument(argument, body))
            .collect::<Result<Vec<_>, _>>()?;
        // A read answers a number (a bigint for `getBigInt64`/`getBigUint64`);
        // a write answers `undefined`.
        let ty = if write {
            self.ctx.krate.types.intern(Type::UNDEFINED)
        } else if element.is_bigint() {
            self.ctx.krate.types.intern(Type::BigInt)
        } else {
            self.ctx.krate.types.intern(Type::Float)
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::DataViewAccess {
                write,
                element,
                view: receiver,
                args,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// Lower a data-property read on the family: `length`, `byteLength`,
    /// `byteOffset`, `buffer`.
    ///
    /// Called from the static-member chain AFTER the receiver is lowered, and
    /// given that receiver, for the same reason the codec reads are: `length`
    /// is a member of nearly every value, so a probe that lowered the receiver
    /// itself would duplicate its side effects on every miss.
    ///
    /// `byteOffset` and `buffer` are VIEW members: storage has neither, so a
    /// read of one on an `ArrayBuffer` declines here and falls through to the
    /// ordinary (absent) field path rather than answering zero.
    pub(in crate::lowering) fn typed_array_member_read(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'_>,
        receiver: smelt_hir::ExprId,
        receiver_ty: smelt_hir::TypeId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let name = member.property.name.as_str();
        let Some((op, ty)) = self.byte_array_property(receiver_ty, name) else {
            return Ok(None);
        };
        let span = self.span(member.span.start, member.span.end);
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ByteArrayOp {
                op,
                bytes: receiver,
                args: Vec::new(),
            },
            ty,
            span,
        })))
    }

    /// The operation a read of the property `name` is on a typed array, a
    /// `DataView` or an `ArrayBuffer`, and its type.
    pub(in crate::lowering) fn byte_array_property(
        &mut self,
        receiver_ty: smelt_hir::TypeId,
        name: &str,
    ) -> Option<(ByteArrayOp, smelt_hir::TypeId)> {
        let is_view = self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::TypedArray);
        let is_storage = self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::ArrayBuffer);
        // A `DataView` has `byteLength`, `byteOffset` and `buffer` and no
        // `length`: it addresses BYTES, so an element count would be a
        // different number for every accessor width. The three it does have
        // are the same ops with the same names on its own runtime type.
        let is_data_view = self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::DataView);
        if !is_view && !is_storage && !is_data_view {
            return None;
        }
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        Some(match name {
            // A view's `length` is its ELEMENT count and its `byteLength` the
            // byte count; they differ for every view wider than a byte. Storage
            // has only `byteLength`.
            "length" if is_view => (ByteArrayOp::Length, float_ty),
            "byteLength" => (ByteArrayOp::ByteLength, float_ty),
            "byteOffset" if is_view || is_data_view => (ByteArrayOp::ByteOffset, float_ty),
            "buffer" if is_view || is_data_view => (ByteArrayOp::Buffer, self.array_buffer_type()),
            _ => return None,
        })
    }

    /// Dispatch a modeled family method: `subarray`, `slice`, `set`, `fill`.
    ///
    /// Registered in the builtin call-handler chain BEFORE the collection and
    /// list dispatches, because `slice`, `set` and `fill` are all names those
    /// own for other receivers; the receiver's lowered type is what decides,
    /// and the handler declines through `receiver_class_hint` before lowering
    /// wherever the receiver's class is knowable from its binding.
    pub(in crate::lowering) fn dispatch_typed_array_method(
        &mut self,
        call: &oxc::ast::ast::CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return Ok(None);
        };
        let member_name = member.property.name.as_str();
        let Some(rule) = smelt_stdlib::typescript_method_rule(
            smelt_stdlib::TypeScriptReceiverKind::TypedArray,
            member_name,
        ) else {
            return Ok(None);
        };
        if rule != RuleId::TsTypedArrayMethod {
            return Ok(None);
        }
        if let Some(hint) = self.receiver_class_hint(&member.object, body)
            && !matches!(
                hint,
                smelt_stdlib::StdlibClass::TypedArray | smelt_stdlib::StdlibClass::ArrayBuffer
            )
        {
            return Ok(None);
        }
        let Some(receiver) = self.dispatched_receiver(&member.object, body)? else {
            return Ok(None);
        };
        let receiver_ty = Self::expr_ty(body, receiver);
        let is_view = self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::TypedArray);
        if !is_view && !self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::ArrayBuffer) {
            return Ok(None);
        }
        // `subarray`, `set` and `fill` are VIEW members: byte storage has no
        // elements to re-view, copy in, or overwrite. Declining rather than
        // erroring keeps the miss falling through to the ordinary member path.
        let op = match member_name {
            "slice" => ByteArrayOp::Slice,
            "subarray" if is_view => ByteArrayOp::Subarray,
            "set" if is_view => ByteArrayOp::Set,
            "fill" if is_view => ByteArrayOp::Fill,
            _ => return Ok(None),
        };
        let arity = Self::typed_array_op_max_arity(op).min(call.arguments.len());
        if matches!(op, ByteArrayOp::Set | ByteArrayOp::Fill) && call.arguments.is_empty() {
            return Err(SmeltError::unsupported(
                self.span(call.span.start, call.span.end),
                format!("`{member_name}` requires at least one argument"),
            ));
        }
        let args = call
            .arguments
            .iter()
            .take(arity)
            .map(|argument| self.argument(argument, body))
            .collect::<Result<Vec<_>, _>>()?;
        let ty = match op {
            // `subarray`/`slice`/`fill` all answer a value of the receiver's own
            // class, which is what keeps `view.subarray(1).byteOffset` typed.
            ByteArrayOp::Subarray | ByteArrayOp::Slice | ByteArrayOp::Fill => receiver_ty,
            _ => self.ctx.krate.types.intern(Type::UNDEFINED),
        };
        Ok(Some(body.push_expr(Expr {
            kind: ExprKind::ByteArrayOp {
                op,
                bytes: receiver,
                args,
            },
            ty,
            span: self.span(call.span.start, call.span.end),
        })))
    }

    /// The number of arguments a family method reads.
    ///
    /// Arguments beyond it are dropped after being lowered for their effects,
    /// as they are for every other modeled member.
    fn typed_array_op_max_arity(op: ByteArrayOp) -> usize {
        match op {
            ByteArrayOp::Set => 2,
            ByteArrayOp::Fill => 3,
            _ => 2,
        }
    }

    /// Lower `Object.keys`/`values`/`entries`/`Reflect.ownKeys` on a view.
    ///
    /// `None` when the receiver is not a concrete view, so the caller keeps its
    /// ordinary record path. An `ArrayBuffer` or `DataView` receiver is the
    /// empty-projection case. `Reflect.ownKeys` answers the same list as
    /// `Object.keys` here: a view has no symbol-keyed own properties and no
    /// non-enumerable own ones.
    pub(in crate::lowering) fn typed_array_projection(
        &mut self,
        op: smelt_hir::DictProjectionOp,
        receiver: smelt_hir::ExprId,
        receiver_ty: smelt_hir::TypeId,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        // Byte STORAGE has no own enumerable properties at all: an
        // `ArrayBuffer` addresses its bytes through accessors, so
        // `Object.keys(buffer)` is `[]` and `Object.values(buffer)` is `[]`,
        // where a view's are its element indices. That is the same distinction
        // `smelt_host_buffer_own_elements` draws on the erased side, and it is
        // answerable here without a record round trip because the storage's
        // emptiness is a property of its CLASS rather than of its bytes.
        // A `DataView` answers the same empty list and for the same reason: it
        // addresses BYTES through accessors and has no own enumerable
        // properties, which is why `JSON.stringify(dataView)` is `{}` where a
        // typed array's is its element indices.
        if self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::ArrayBuffer)
            || self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::DataView)
        {
            return self.empty_projection_expression(op, span, body);
        }
        if !self.is_modeled_class(receiver_ty, smelt_stdlib::StdlibClass::TypedArray) {
            return None;
        }
        let span = self.span(span.start, span.end);
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let (byte_op, ty) = match op {
            smelt_hir::DictProjectionOp::Keys
            | smelt_hir::DictProjectionOp::OwnKeys
            | smelt_hir::DictProjectionOp::OwnNames => (
                ByteArrayOp::IndexKeys,
                self.ctx.krate.types.intern(Type::List(string_ty)),
            ),
            smelt_hir::DictProjectionOp::Values => (
                ByteArrayOp::Elements,
                self.ctx.krate.types.intern(Type::List(float_ty)),
            ),
            smelt_hir::DictProjectionOp::Entries => {
                let pair_ty = self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Tuple(Vec::from([string_ty, float_ty])));
                (
                    ByteArrayOp::IndexEntries,
                    self.ctx.krate.types.intern(Type::List(pair_ty)),
                )
            }
            // `for...in` keys and the remaining projections are not the view's
            // own-property question; they keep the ordinary path.
            _ => return None,
        };
        Some(body.push_expr(Expr {
            kind: ExprKind::ByteArrayOp {
                op: byte_op,
                bytes: receiver,
                args: Vec::new(),
            },
            ty,
            span,
        }))
    }

    /// The empty list a projection of byte STORAGE answers.
    ///
    /// Typed to match the projection, so `Object.keys(buffer).join(",")` still
    /// sees a `List<String>` and `Object.values(buffer)` a `List<Float>`: an
    /// empty list of the right element type rather than an erased one.
    fn empty_projection_expression(
        &mut self,
        op: smelt_hir::DictProjectionOp,
        span: oxc::span::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let span = self.span(span.start, span.end);
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let item_ty = match op {
            smelt_hir::DictProjectionOp::Keys
            | smelt_hir::DictProjectionOp::OwnKeys
            | smelt_hir::DictProjectionOp::OwnNames => string_ty,
            smelt_hir::DictProjectionOp::Values => float_ty,
            smelt_hir::DictProjectionOp::Entries => self
                .ctx
                .krate
                .types
                .intern(Type::Tuple(Vec::from([string_ty, float_ty]))),
            _ => return None,
        };
        let ty = self.ctx.krate.types.intern(Type::List(item_ty));
        Some(body.push_expr(Expr {
            kind: ExprKind::ListLit(Vec::new()),
            ty,
            span,
        }))
    }

    /// Lower a SPREAD of a concrete view (`[...view]`, `Array.from(view)`).
    ///
    /// `None` when the value is not a view. Spreading a view iterates its
    /// elements, which the family decodes itself; the erased iterable path
    /// would read them back out of a marker record as `unknown`.
    pub(in crate::lowering) fn typed_array_spread_list(
        &mut self,
        value: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> Option<smelt_hir::ExprId> {
        let value_ty = Self::expr_ty(body, value);
        if !self.is_modeled_class(value_ty, smelt_stdlib::StdlibClass::TypedArray) {
            return None;
        }
        Some(self.typed_array_elements_expression(value, span, body))
    }

    /// Lower the family's ELEMENTS, which is what iteration and spreading need.
    ///
    /// A `List<Float>` at the view's own width and signedness. Kept as one op
    /// so `for (const b of view)`, `[...view]` and `Array.from(view)` share one
    /// decode rather than each growing their own.
    pub(in crate::lowering) fn typed_array_elements_expression(
        &mut self,
        receiver: smelt_hir::ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::ExprId {
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let ty = self.ctx.krate.types.intern(Type::List(float_ty));
        body.push_expr(Expr {
            kind: ExprKind::ByteArrayOp {
                op: ByteArrayOp::Elements,
                bytes: receiver,
                args: Vec::new(),
            },
            ty,
            span,
        })
    }
}
