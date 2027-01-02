//! Rvalue dispatch: one arm per `Rvalue` variant, each handing its operands to
//! the family that renders it. The match stays exhaustive, so a new op fails to
//! compile here until it has an arm.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Converts an rvalue to its Rust text representation.
    pub(super) fn rvalue_expr(&self, value: &Rvalue) -> Result<RustExpr, EmitError> {
        self.rvalue_expr_for_dest(value, self.none_ty)
    }

    /// Converts an rvalue to Rust text using the destination type when it affects emission.
    ///
    /// A destination of a mapped type (`Partial<T>`, a function's declared
    /// return type) is written as the base it is stored as.
    pub(super) fn rvalue_expr_for_dest(
        &self,
        value: &Rvalue,
        declared_dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let dest_ty = self.mir.types.stored(declared_dest_ty);
        if let Some(read) = self.dynamic_read_expr(value, dest_ty)? {
            return Ok(read);
        }
        let typed = self.typed_rvalue_expr(value, dest_ty)?;
        self.answer_strayed(value, typed, dest_ty)
    }

    /// [`Self::rvalue_expr_for_dest`] for lists that hold their own type.
    fn typed_rvalue_expr(&self, value: &Rvalue, dest_ty: TypeId) -> Result<RustExpr, EmitError> {
        let mut text = self.rvalue_expr_for_dest_inner(value, dest_ty)?;
        if rvalue_answers_host_text(value) {
            text = self.host_text_at_type(text, dest_ty);
        }
        // List-producing operations (concat/slice/flat/map/copy/…) emit a bare
        // `Vec`, but `Type::List` lowers to the identity-bearing `SmeltList`.
        // Coerce through `Into` at this single choke point: it wraps a bare `Vec`
        // in a list of its own (`From<Vec<T>>`), and is a no-op on a rvalue that
        // already produced a `SmeltList` (the blanket `From<T> for T`). A value
        // known to be a `SmeltList` is written without it: the no-op hands on the
        // same list, so the aliasing is the same either way.
        if let Some(Type::List(item)) = self.mir.types.get(dest_ty) {
            if text.is_smelt_list() || self.reads_smelt_list(value, dest_ty)? {
                return Ok(text);
            }
            return Ok(RustExpr::atom(format!(
                "Into::<{container}<_>>::into({text})",
                container = self.list_container(*item),
                text = text.delimited()
            )));
        }
        Ok(text)
    }

    /// Whether `value` reads a list held at the destination's own type
    /// `dest_ty`: the read is then the held `SmeltList`, a handle on the same
    /// list. Only a local kept in a plain `Vec` (`emitter::vec_list_locals`)
    /// holds a list as anything else.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only a plain read hands on a list held elsewhere"
    )]
    fn reads_smelt_list(&self, value: &Rvalue, dest_ty: TypeId) -> Result<bool, EmitError> {
        let held = match value {
            Rvalue::Use(operand @ (Operand::Copy(place) | Operand::Move(place))) => {
                if matches!(place, Place::Local(local) if self.local_is_vec_list(*local)) {
                    return Ok(false);
                }
                self.operand_ty(operand)?
            }
            Rvalue::GlobalGet { global } => match self.mir.global(*global) {
                Some(slot) => slot.ty,
                None => return Ok(false),
            },
            _ => return Ok(false),
        };
        Ok(self.mir.types.stored(held) == dest_ty)
    }

    /// A fresh list (`smelt_mir::rvalue_mints_fresh_list`) bound to a local
    /// held in a plain `Vec<T>` (`emitter::vec_list_locals`): the elements of
    /// what the operation builds. Most list operations build a bare `Vec`, for
    /// which the conversion is the identity; the rest hand back a `SmeltList`
    /// nothing else holds, whose buffer is unwrapped. This is the `Vec`
    /// counterpart of the `Into::<SmeltList<_>>` choke point above.
    pub(super) fn fresh_vec_list_expr(
        &self,
        value: &Rvalue,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(self
            .rvalue_expr_for_dest_inner(value, self.mir.types.stored(dest_ty))?
            .into_vec_elements())
    }

    /// A plain read of `operand` at the destination.
    ///
    /// An optional value read at the ERASED carrier keeps its absence:
    /// `SmeltUnknown` has an `Undefined` arm, so `let output: unknown =
    /// data` with `data: object | null | undefined` is `undefined` when
    /// `data` is, exactly as in JavaScript. Asserting presence instead
    /// (the second rule) panicked as soon as a caller passed `undefined`
    /// as `None` (remeda `prop(undefined, 'a')`). A type parameter the
    /// function carries erased renders as that same carrier, so
    /// `defaultValue as TDefault` with `defaultValue?: TDefault` is
    /// `undefined` too (radash `get(null, 'a')`), not a panic.
    pub(super) fn use_expr(
        &self,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        // A function at an object type: its `name` and `length` read off the
        // operand itself, where the static name is known.
        if let Some(record) = self.function_record_expr(
            function_name::FunctionValue::Operand(operand),
            self.operand_ty(operand)?,
            dest_ty,
        )? {
            return Ok(record);
        }
        let dest_erased = matches!(self.mir.types.get(dest_ty), Some(Type::Unknown))
            || matches!(self.mir.types.get(dest_ty), Some(Type::TypeParam { .. }))
                && self.renders_erased(dest_ty).unwrap_or(false);
        // The same read of a `T | null | undefined`: each absence keeps its
        // own tag.
        if dest_erased
            && let (base, true, true) =
                smelt_hir::type_normalize::peel_optional(&self.mir.types, self.operand_ty(operand)?)
            && base == dest_ty
        {
            return Ok(RustExpr::atom(format!(
                "{}({})",
                crate::NULLISH_UNKNOWN_OR_UNDEFINED_FN,
                self.operand_expr(operand)?.cloned_value().delimited()
            )));
        }
        if dest_erased
            && matches!(
                self.mir.types.get(self.operand_ty(operand)?),
                Some(Type::Optional(inner, _)) if *inner == dest_ty
            )
        {
            // The absence of a `T | null` is `null`, not `undefined`.
            if self.optional_absence(self.operand_ty(operand)?) == smelt_hir::Absence::Null {
                return Ok(self.operand_expr(operand)?.cloned_value().postfix(format!(
                    ".unwrap_or({})",
                    Self::absent_tag(smelt_hir::Absence::Null)
                )));
            }
            return Ok(RustExpr::atom(format!(
                "{}({})",
                crate::OPTIONAL_UNKNOWN_OR_UNDEFINED_FN,
                self.operand_expr(operand)?.cloned_value().delimited()
            )));
        }
        if matches!(
            self.mir.types.get(self.operand_ty(operand)?),
            Some(Type::Optional(inner, _))
                if *inner == dest_ty
                    && !matches!(self.mir.types.get(dest_ty), Some(Type::Function(_)))
        ) {
            // The owned read of the optional, unwrapped: a `copy` place reads
            // as ONE `.clone()` (`operand_expr` never clones what is already
            // owned, so a regex match's captures are not copied twice per
            // request in Hono's router), and a `move` — the optional's last
            // use (`MoveOnLastUse`) — unwraps the place itself with no copy.
            //
            // An optional LOCAL is the function's own state, filled before
            // the source asserts it (`let result: R | undefined` of a
            // memoizing wrapper), and unwraps as a hand port would. One that
            // may be absent where a lifted `T` is asserted is what the `T`
            // spells absence as.
            if let Some(Type::TypeParam { name }) = self.mir.types.get(dest_ty)
                && self.is_lifted_type_param(dest_ty)
                && self.may_be_asserted_absent(operand)
            {
                let absence = self.optional_absence(self.operand_ty(operand)?);
                let absent = self.absence_of_type_param(*name, absence)?;
                return Ok(self
                    .operand_expr(operand)?
                    .postfix(format!(".unwrap_or_else(|| {})", absent.delimited())));
            }
            return Ok(self
                .operand_expr(operand)?
                .postfix(absent_value::PRESENT_AFTER_NARROWING));
        }
        self.value_at_type(operand, dest_ty)
    }

    /// Render an rvalue at a destination type, before list-identity coercion.
    ///
    /// This is the dispatch body behind [`Self::rvalue_expr_for_dest`]: it
    /// matches every `Rvalue` variant and produces the raw Rust expression for
    /// it. The public wrapper then applies the single `SmeltList` `Into`
    /// choke-point coercion for list-typed destinations, so variants here may
    /// freely emit bare `Vec` expressions.
    fn rvalue_expr_for_dest_inner(
        &self,
        value: &Rvalue,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match value {
            Rvalue::Use(operand) | Rvalue::StoreBack(operand) => {
                let _elements = self.converts_for(dest_ty);
                self.use_expr(operand, dest_ty)
            }
            // `this` is dynamically scoped: the receiver is whatever the
            // innermost active call installed, so the read is a runtime channel
            // read rather than a local. See `Rvalue::BindThis` for the install.
            // The instance a call installed, when it is one of the class asked for.
            Rvalue::ThisRead => Ok(RustExpr::chain(match self.asked_instance(dest_ty) {
                Some(class_ty) => format!(
                    "smelt_frame_this.instance::<{}>()",
                    self.rendered_type(class_ty)?
                ),
                None => self.this_read_text().to_owned(),
            })),
            // Overwritten by the literal's method right after the record is
            // built; the field type's default is never observed.
            Rvalue::MethodPlaceholder => self.default_value(dest_ty),
            // A slot of the accessor storage returns the plain value: a getter
            // or a setter that can throw does it by the panic route.
            Rvalue::AccessorFunction { slot, function, .. } => self.value_at_type(function, *slot),
            Rvalue::AccessorSet {
                receiver,
                field,
                value: written,
            } => self.accessor_set_expr(receiver, *field, written),
            Rvalue::KeyedAccessorSet {
                receiver,
                key,
                value: written,
            } => self.keyed_accessor_set_expr(receiver, key, written),
            Rvalue::RequirePromiseReceiver { builtin } => Ok(RustExpr::chain(format!(
                "smelt_require_promise_receiver(&{this}, {builtin:?})",
                this = self.this_read_text()
            ))),
            Rvalue::BindThis { callee, receiver } => {
                self.bind_this_expr(callee, Some(receiver), dest_ty)
            }
            Rvalue::BindOwnThis { callee } => self.bind_this_expr(callee, None, dest_ty),
            Rvalue::GeneratorYield {
                value,
                unwind,
                cleanup,
                delegate,
            } => self.generator_yield_expr(
                value,
                unwind.as_ref(),
                cleanup.as_ref(),
                delegate.as_ref(),
            ),
            Rvalue::GeneratorDone { result } => self.generator_done_expr(result),
            Rvalue::GeneratorStarted { generator } => {
                Ok(self.operand_expr(generator)?.postfix(".is_started()"))
            }
            Rvalue::GeneratorValue { result } => self.generator_value_expr(result, dest_ty),
            Rvalue::GeneratorYielded { value: yielded } => {
                self.generator_yielded_expr(yielded, dest_ty)
            }
            Rvalue::GeneratorCompleted { value: completed } => {
                self.generator_completed_expr(completed.as_ref(), dest_ty)
            }
            Rvalue::GeneratorFromProtocol {
                source,
                next,
                next_with,
                close,
                close_with,
                throw_with,
            } => self.generator_from_protocol_expr(
                source.as_ref(),
                next,
                [
                    next_with.as_ref(),
                    close.as_ref(),
                    close_with.as_ref(),
                    throw_with.as_ref(),
                ],
                dest_ty,
            ),
            Rvalue::List(items) => self.list_literal_expr(value, items, dest_ty),
            Rvalue::Set(items) => self.set_literal_expr(items, dest_ty),
            Rvalue::Dict(entries) => self.dict_literal_expr(entries, dest_ty),
            Rvalue::Tuple(items) => self.tuple_literal_expr(items, dest_ty),
            Rvalue::Binary { op, lhs, rhs } => self.binary_expr(*op, lhs, rhs, dest_ty),
            Rvalue::Unary { op, operand } => self.unary_expr(*op, operand, dest_ty),
            Rvalue::FunctionTableLookup { key, cases } => {
                self.function_table_lookup_expr(key, cases, dest_ty)
            }
            Rvalue::OptionalField { receiver, field } => {
                self.optional_field_expr_for_dest(receiver, *field, dest_ty)
            }
            Rvalue::OptionalIndex {
                receiver,
                index,
                from_end,
            } => {
                let read = |ty| self.optional_index_expr(receiver, index, *from_end, ty);
                self.held_entry_expr(receiver, index, dest_ty, read)?
                    .map_or_else(|| read(dest_ty), Ok)
            }
            Rvalue::OptionalMethod {
                receiver,
                method,
                args,
                ..
            } => {
                let read = |ty| self.optional_method_expr(receiver, *method, args, ty);
                let held = match args.as_slice() {
                    [key] if self.symbol_name(*method)? == "get" => {
                        self.held_entry_expr(receiver, key, dest_ty, read)?
                    }
                    _ => None,
                };
                held.map_or_else(|| read(dest_ty), Ok)
            }
            Rvalue::UnionMethod {
                receiver,
                method,
                args,
                ..
            } => self.union_method_expr(receiver, *method, args, dest_ty),
            Rvalue::BoundMethod {
                receiver,
                bound,
                method,
                args,
                ..
            } => self.bound_method_expr(receiver, *bound, *method, args, dest_ty),
            Rvalue::PyValueRead {
                value: read,
                target,
                can_fail: false,
            } => {
                let known = self.python_bound_read_text(read, *target)?;
                self.rendered_at_type(&known, *target, dest_ty, &self.render_scope())
            }
            Rvalue::BoundField {
                receiver,
                bound,
                field,
            } => self.bound_field_expr(receiver, *bound, *field, dest_ty),
            Rvalue::BoundValue { value: held, bound } => {
                self.bound_value_expr(held, *bound, dest_ty)
            }
            Rvalue::AbortOp { op, args } => self.abort_op_expr(*op, args, dest_ty),
            Rvalue::CryptoOp { op, args } => self.crypto_op_expr(*op, args, dest_ty),
            Rvalue::HostModuleCall { op, args } => self.host_module_rvalue_expr(*op, args),
            // The ONE global object: every reference is a handle on the same
            // shared record (see `runtime/object_model.rs`).
            Rvalue::GlobalObject => Ok(RustExpr::atom(format!(
                "{}()",
                crate::thrown::GLOBAL_OBJECT_FN
            ))),
            Rvalue::ErrorNew {
                class_name,
                message,
                names,
                values,
                options,
            } => {
                let made =
                    self.error_new_expr(class_name, message, names, values, options.as_ref())?;
                Ok(
                    if class_name == "DOMException" || self.is_object_handle_type(dest_ty) {
                        made
                    } else {
                        made.postfix(".into_smelt_unknown()")
                    },
                )
            }
            Rvalue::FormDataNew => Ok(RustExpr::atom("SmeltFormData::new()")),
            Rvalue::FormDataOp { op, form, args } => {
                self.form_data_op_expr(*op, form, args, dest_ty)
            }
            Rvalue::UrlSearchParamsNew { init } => self.url_search_params_new_expr(init.as_ref()),
            Rvalue::UrlSearchParamsOp { op, params, args } => {
                self.url_search_params_op_expr(*op, params, args, dest_ty)
            }
            Rvalue::UrlOp { op, url, args } => self.url_op_expr(*op, url, args, dest_ty),
            Rvalue::PythonDivision { op, lhs, rhs, .. } => self.python_division_expr(*op, lhs, rhs),
            Rvalue::PyExceptionNew { classes, args } => self.py_exception_new_expr(classes, args),
            Rvalue::PyStr { value: text_of } => self.py_text_expr(text_of, false),
            Rvalue::PyValueTypeName {
                value: named,
                qualified,
            } => self.python_type_name(named, *qualified),
            Rvalue::PyValueInstance {
                value: tested,
                targets,
            } => self.python_value_instance(tested, targets),
            // `repr(n)` of an `int` is `str(n)`, its decimal digits.
            Rvalue::PyRepr { value: number }
                if self.mir.types.get(self.operand_ty(number)?) == Some(&Type::PyInt)
                    && !self.context.demand().has(Need::IntMembers) =>
            {
                self.primitive_cast_expr(smelt_hir::PrimitiveCastOp::ToString, number, dest_ty)
            }
            Rvalue::PyRepr { value: text_of } => self.py_text_expr(text_of, true),
            Rvalue::PyJsonDumps {
                value: json_value,
                indent,
                refusable: _,
            } => self.py_json_dumps_expr(json_value, indent.as_ref(), false),
            Rvalue::PyExceptionArgs { exception } => {
                let exception_text = self.operand_expr(exception)?;
                Ok(exception_text.postfix(".args()"))
            }
            Rvalue::PyExceptionTypeName {
                exception,
                qualified,
            } => Ok(self.operand_expr(exception)?.postfix(if *qualified {
                ".qualified_type_name().to_owned()"
            } else {
                ".type_name().to_owned()"
            })),
            Rvalue::PyWrite {
                text,
                stderr,
                flush,
            } => {
                let written = self.operand_expr(text)?;
                let writer = match (stderr, flush) {
                    (true, _) => "smelt_print_error",
                    (false, true) => "smelt_print_now",
                    (false, false) => "smelt_print",
                };
                Ok(RustExpr::atom(format!(
                    "{{ {writer}(format_args!(\"{{}}\", {})); }}",
                    written.delimited()
                )))
            }
            Rvalue::PyExceptionValue { exception, all } => Ok(self
                .operand_borrow_expr(exception)?
                .postfix(if *all { ".values()" } else { ".value()" })),
            Rvalue::PyExceptionClassOf { exception } => {
                Ok(self.operand_borrow_expr(exception)?.postfix(".class()"))
            }
            Rvalue::PyExceptionClassNew { classes } => self.py_exception_class_expr(classes),
            Rvalue::PyExceptionClassBelow { class, classes } => {
                let names = self.py_class_tags_literal(classes);
                Ok(self
                    .operand_borrow_expr(class)?
                    .postfix(format!(".is_below({names})")))
            }
            Rvalue::PyExceptionClassName { class } => Ok(self
                .operand_borrow_expr(class)?
                .postfix(".name().to_owned()")),
            Rvalue::PyExceptionContext { exception } => {
                Ok(self.operand_borrow_expr(exception)?.postfix(".context()"))
            }
            Rvalue::PyExceptionHandling { step, exception } => {
                let (receiver, method) = match step {
                    smelt_hir::PyHandlingStep::Raised => (self.operand_expr(exception)?, "raised"),
                    smelt_hir::PyHandlingStep::Noted => (self.operand_expr(exception)?, "noted"),
                    smelt_hir::PyHandlingStep::Starts => {
                        (self.operand_borrow_expr(exception)?, "handling")
                    }
                    smelt_hir::PyHandlingStep::Ends => {
                        (self.operand_borrow_expr(exception)?, "handled")
                    }
                };
                Ok(receiver.postfix(format!(".{method}()")))
            }
            Rvalue::PyExceptionTraceback { .. } => Ok(RustExpr::path("SmeltPyTraceback")),
            Rvalue::PyExceptionCaughtBy {
                exception,
                classes,
                catches_unclassified,
            } => self.py_exception_caught_by_expr(exception, classes, *catches_unclassified),
            Rvalue::PyExceptionArgsNew { args, of_os_error } => {
                self.py_exception_args_new_expr(args, *of_os_error)
            }
            Rvalue::PyExceptionFromInstance { instance } => {
                self.py_exception_from_instance_expr(instance)
            }
            Rvalue::PyExceptionInstance { exception, class } => {
                self.py_exception_instance_expr(exception, *class)
            }
            Rvalue::PyExceptionDefaultText { instance, repr } => {
                let instance_text = self.operand_borrow_expr(instance)?;
                let method = if *repr {
                    "py_default_repr"
                } else {
                    "py_default_str"
                };
                Ok(instance_text.postfix(format!(".{method}()")))
            }
            Rvalue::MethodCheck {
                receiver,
                method,
                callee,
            } => {
                let receiver_text = self.operand_borrow_expr(receiver)?;
                // The kinds of value that are known to have it, which most calls meet.
                let kinds = [
                    (
                        "String",
                        smelt_stdlib::erased_string_prototype_method(method),
                    ),
                    ("Array", smelt_stdlib::erased_array_prototype_method(method)),
                    (
                        "Number",
                        smelt_stdlib::erased_number_prototype_method(method),
                    ),
                ];
                let having: Vec<_> = kinds
                    .iter()
                    .filter(|(_, found)| found.is_some())
                    .map(|(kind, _)| format!("SmeltUnknown::{kind}(_)"))
                    .collect();
                let check = format!(
                    "smelt_check_method(&{receiver_text}, {method:?}, {callee:?})",
                    receiver_text = receiver_text.tight()
                );
                Ok(RustExpr::atom(if having.is_empty() {
                    check
                } else {
                    format!(
                        "if !matches!({receiver_text}, {having}) {{ {check} }}",
                        receiver_text = receiver_text.delimited(),
                        having = having.join(" | ")
                    )
                }))
            }
            // Lowering gives each of these a call terminator (`fallible_op`).
            Rvalue::Base64Transcode { .. }
            | Rvalue::PythonDictRead { .. }
            | Rvalue::PyValueRead { .. }
            | Rvalue::PyValueCall { .. }
            | Rvalue::PyValueMeasured { .. }
            | Rvalue::PyValueMethod { .. }
            | Rvalue::PyValueContains { .. }
            | Rvalue::PyValueIterate { .. }
            | Rvalue::PyValueUnpack { .. }
            | Rvalue::PySorted { .. }
            | Rvalue::PyListSort { .. }
            | Rvalue::PyExtremum { .. }
            | Rvalue::BindingCheck { .. }
            | Rvalue::ListCheck { .. }
            | Rvalue::PropertyWriteCheck { .. }
            | Rvalue::PropertyReadCheck { .. }
            | Rvalue::DictPopItem { .. }
            | Rvalue::CheckedCollectionNext { .. }
            | Rvalue::PythonSequenceRead { .. }
            | Rvalue::PythonStepSlice { .. }
            | Rvalue::PyJsonLoads { .. }
            | Rvalue::PythonSliceDelete { .. }
            | Rvalue::PythonSliceAssign { .. }
            | Rvalue::PythonListExtrema { .. }
            | Rvalue::ListIndex { .. }
            | Rvalue::ErasedPatternCall { .. }
            | Rvalue::GlobalPattern { .. }
            | Rvalue::GeneratorNext { builtin: false, .. }
            | Rvalue::GeneratorCollect { builtin: false, .. }
            | Rvalue::GeneratorTake { builtin: false, .. }
            | Rvalue::ListRemove { .. }
            | Rvalue::PythonListRead { .. }
            | Rvalue::PythonUnpack { .. }
            | Rvalue::RegExpCompile { .. }
            | Rvalue::DataViewAccess { .. }
            | Rvalue::BigIntCall { .. }
            | Rvalue::UrlNew { .. }
            | Rvalue::PyListPopAt { .. }
            | Rvalue::PyListDeleteAt { .. }
            | Rvalue::PyListStoreAt { .. }
            | Rvalue::PyFormat { .. }
            | Rvalue::PyFormatDynamic { .. }
            | Rvalue::JsonParse { .. } => Err(EmitError::new(
                "internal: a fallible operation reached the assignment path",
            )),
            Rvalue::TextEncoderNew => Ok(RustExpr::atom("SmeltTextEncoder::new()")),
            Rvalue::TextDecoderNew { label } => self.text_decoder_new_expr(label.as_ref()),
            Rvalue::TextEncoderOp { op, encoder, args } => {
                self.text_encoder_op_expr(*op, encoder, args, dest_ty)
            }
            Rvalue::TextDecoderOp { op, decoder, args } => {
                self.text_decoder_op_expr(*op, decoder, args, dest_ty)
            }
            Rvalue::ByteArrayOp { op, bytes, args } => {
                self.byte_array_op_expr(*op, bytes, args, dest_ty)
            }
            // A `checked` view is fallible: `typed_array_view_call`.
            Rvalue::TypedArrayNew {
                class_name, args, ..
            } => self.typed_array_new_expr(class_name, args),
            // A real read: a server must see its environment (`PORT`). The
            // profile's one fixed variable, `TZ`, never reaches here.
            // A program that holds `process.env` as a value can write to it.
            Rvalue::ProcessEnvRead { name } if self.context.demand().has(Need::ProcessEnv) => {
                Ok(RustExpr::chain(format!(
                    "smelt_process_env().get(smelt_text!({name:?})).flatten()"
                )))
            }
            Rvalue::ProcessEnvRead { name } => {
                Ok(RustExpr::loose(format!("::std::env::var({name:?}).ok()")))
            }
            Rvalue::ProcessEnv => Ok(RustExpr::atom("smelt_process_env()")),
            Rvalue::ProcessArgv => Ok(self.process_argv_expr()),
            Rvalue::ConsoleValue => {
                self.context.mark_console_inspect_used();
                Ok(RustExpr::atom("smelt_console()"))
            }
            Rvalue::ProcessStream { stderr } => {
                Ok(RustExpr::atom(format!("smelt_process_stream({stderr})")))
            }
            Rvalue::StreamWrite { text, stderr } => {
                let written = self.operand_expr(text)?;
                let shown = written
                    .string_literal_token()
                    .map_or_else(|| format!("&{}", written.tight()), ToOwned::to_owned);
                Ok(RustExpr::atom(format!(
                    "smelt_stream_write({shown}, {stderr})"
                )))
            }
            Rvalue::EventEmitterNew => Ok(RustExpr::atom("SmeltEventEmitter::new()")),
            Rvalue::SqliteOpen { path } => self.sqlite_open_expr(path),
            Rvalue::SqliteOp { op, receiver, args } => {
                self.sqlite_op_expr(*op, receiver, args, dest_ty)
            }
            Rvalue::EventEmitterOp { op, emitter, args } => {
                self.event_emitter_op_expr(*op, emitter, args)
            }
            Rvalue::HttpCreateFetchServer { fetch } => self.http_create_fetch_server_expr(fetch),
            Rvalue::HttpCreateServer { handler } => self.http_create_server_expr(handler),
            Rvalue::HttpServerOp { op, server, args } => {
                self.http_server_op_expr(*op, server, args)
            }
            Rvalue::IncomingMessageOp { op, message } => {
                self.incoming_message_op_expr(*op, message, dest_ty)
            }
            Rvalue::ServerResponseOp { op, response, args } => {
                self.server_response_op_expr(*op, response, args)
            }
            Rvalue::RequestNew {
                input,
                method,
                headers,
                body,
                signal,
                init_members,
            } => self.request_new_expr(
                input,
                method.as_ref(),
                headers.as_ref(),
                body.as_ref(),
                signal.as_ref(),
                init_members,
            ),
            Rvalue::RequestOp {
                op: smelt_hir::RequestOp::Json,
                request,
                args,
            } if let Some(target) = self.json_body_decode_target(dest_ty) => {
                self.json_body_decode_expr(request, args, target)
            }
            Rvalue::RequestOp { op, request, args } => self.request_op_expr(*op, request, args),
            Rvalue::ResponseNew {
                op,
                body,
                status,
                status_text,
                headers,
                ..
            } => self.response_new_expr(
                *op,
                body.as_ref(),
                status.as_ref(),
                status_text.as_ref(),
                headers.as_ref(),
            ),
            Rvalue::ResponseOp {
                op: smelt_hir::ResponseOp::Json,
                response,
                args,
            } if let Some(target) = self.json_body_decode_target(dest_ty) => {
                self.json_body_decode_expr(response, args, target)
            }
            Rvalue::ResponseOp { op, response, args } => self.response_op_expr(*op, response, args),
            Rvalue::PyCallBinding { step, args } => self.py_call_binding_expr(step, args),
            Rvalue::PyBytesLiteral { bytes } => Ok(RustExpr::atom(format!(
                "SmeltPyBytes::new(b\"{}\")",
                bytes.escape_ascii()
            ))),
            Rvalue::PyLibraryCall { function, args } => self.py_library_call_expr(*function, args),
            Rvalue::PyCollectionNew { ctor, args } => {
                let (text, source_ty) = self.py_collection_new_expr(*ctor, args, Some(dest_ty))?;
                self.rendered_at_type(&text, source_ty, dest_ty, &self.render_scope())
            }
            Rvalue::PyCollectionOp {
                method,
                receiver,
                args,
            } => {
                let (text, source_ty) = self.py_collection_op_expr(*method, receiver, args)?;
                if source_ty == dest_ty || source_ty == self.none_ty {
                    Ok(text)
                } else {
                    self.rendered_at_type(&text, source_ty, dest_ty, &self.render_scope())
                }
            }
            Rvalue::HeadersNew { init } => self.headers_new_expr(init.as_ref()),
            Rvalue::HeadersOp { op, headers, args } => {
                self.headers_op_expr(*op, headers, args, dest_ty)
            }
            Rvalue::OptionalCoalesce { optional, fallback } => {
                self.optional_coalesce_expr(optional, fallback, dest_ty)
            }
            Rvalue::OptionalDefault { optional, fallback } => {
                self.optional_default_expr(optional, fallback, dest_ty)
            }
            // A `rebound` check is fallible and emitted as a call terminator
            // (`rebound_instance_of_call`); an assignment holds only the plain one.
            Rvalue::InstanceOf {
                value: operand,
                class,
                ..
            } => self.instance_of_expr(operand, *class),
            Rvalue::ClassValue { class, constructor } => {
                self.class_value_at(*class, constructor.as_ref(), dest_ty)
            }
            Rvalue::StaticDispatch {
                class,
                member,
                args,
                ..
            } => self.static_dispatch_value(*class, *member, args, dest_ty),
            Rvalue::InstanceOfValue { value, target } => self.instance_of_value(value, target),
            Rvalue::Construct { callee, args } => self.construct_expr(callee, args, dest_ty),
            Rvalue::ConstructSpread { callee, args } => {
                self.construct_spread_expr(callee, args, dest_ty)
            }
            Rvalue::ConstructLike {
                value: constructed,
                args,
            } => self.construct_like_expr(constructed, args, dest_ty),
            Rvalue::UnknownIs {
                value: unknown_value,
                kind,
            } => self.tag_check(unknown_value, *kind).map(RustExpr::from),
            Rvalue::TypeofValue {
                value: unknown_value,
            } => self.typeof_value(unknown_value),
            Rvalue::UnionArmTest {
                value: tested,
                arms,
            } => self.union_arm_test_expr(tested, arms),
            Rvalue::PrototypeSentinel {
                value: unknown_value,
                own_slot_shadows,
            } => self.prototype_sentinel_expr(unknown_value, *own_slot_shadows),
            Rvalue::BoxPrimitive { value } => self.box_primitive_expr(value),
            Rvalue::ObjectFromPrototype { prototype } => self.object_from_prototype_expr(prototype),
            Rvalue::DefineProperties {
                target,
                descriptors,
            } => self.define_properties_expr(target, descriptors),
            Rvalue::ReflectDefine {
                target,
                key,
                descriptor,
            } => self.reflect_expr("smelt_reflect_define", &[target, descriptor, key], &[], ""),
            Rvalue::PropertyDescriptor { target, key } => match key {
                Some(asked) => {
                    self.reflect_expr("smelt_own_property_descriptor", &[target, asked], &[], "")
                }
                None => self.reflect_expr("smelt_own_property_descriptors", &[target], &[], ""),
            },
            Rvalue::ReflectGet {
                target,
                key,
                receiver,
            } => self.reflect_expr("smelt_reflect_get", &[target, key], &[receiver], ""),
            Rvalue::ReflectSet {
                target,
                key,
                value,
                receiver,
            } => {
                let holder = match receiver {
                    Some(object) => format!(", Some({})", self.erased_argument(object)?),
                    None => ", None".to_owned(),
                };
                self.reflect_expr("smelt_reflect_set", &[target, key], &[value], &holder)
            }
            Rvalue::SetPrototypeOf { target, prototype } => {
                let call = self.set_prototype_of_expr(target, prototype)?;
                // Lowered as an effect with no value: the source reads the
                // target again for the call's result.
                if dest_ty == self.none_ty {
                    Ok(RustExpr::atom(format!(
                        "{{ let _ = {}; }}",
                        call.delimited()
                    )))
                } else {
                    Ok(call)
                }
            }
            Rvalue::PropertyKept { object, field } => self.property_kept(object, *field),
            Rvalue::EntriesKept { container } => self.entries_kept(container),
            Rvalue::ClaimedRead {
                value: answer,
                target,
                missing,
                adds,
            } => {
                let taken = self.claimed_read(answer, *target, missing.as_deref(), *adds)?;
                self.rendered_at_type(&taken, *target, dest_ty, &self.render_scope())
            }
            Rvalue::PropertyReadAt {
                read,
                field,
                target,
            } => {
                let taken = self.property_read_at(read, *field, *target)?;
                self.rendered_at_type(&taken, *target, dest_ty, &self.render_scope())
            }
            Rvalue::UnknownCast {
                value: unknown_value,
                target,
            } => {
                let _elements = self.converts_for(dest_ty);
                self.unknown_cast_expr(unknown_value, *target, dest_ty)
            }
            Rvalue::Struct { class, fields } => self.struct_literal_expr(*class, fields, dest_ty),
            Rvalue::ExternalClassInstance { class, args } => {
                self.external_class_instance_at_dest_expr(*class, args, dest_ty)
            }
            Rvalue::Len { operand } => self.len_expr(operand, dest_ty),
            Rvalue::IsEmpty { operand, negated } => self.is_empty_expr(operand, *negated),
            Rvalue::FunctionName { operand } => self.function_name_expr(operand, dest_ty),
            Rvalue::FunctionNamedAs { function, source } => {
                self.function_named_as_expr(function, source, dest_ty)
            }
            Rvalue::NumericAbs { operand } => self.numeric_abs_expr(operand),
            Rvalue::NumericRound { op, operand } => self.numeric_round_expr(*op, operand, dest_ty),
            Rvalue::NumericExtrema { op, args, spread } => {
                self.numeric_extrema_expr(*op, args, spread.as_ref(), dest_ty)
            }
            Rvalue::NumericHypot { args } => self.numeric_hypot_expr(args),
            Rvalue::NumericPredicate { op, operand } => self.numeric_predicate_expr(*op, operand),
            Rvalue::NumericUnaryFunc { op, operand } => self.numeric_unary_func_expr(*op, operand),
            Rvalue::NumericPow { base, exponent } => self.numeric_pow_expr(base, exponent),
            Rvalue::NumericAtan2 { y, x } => self.numeric_atan2_expr(y, x),
            Rvalue::NumericRandom => Ok(RustExpr::atom("rand::random::<f64>()")),
            Rvalue::NumericRandomInt { start, end } => self.numeric_random_int_expr(start, end),
            Rvalue::NumericToStringRadix { operand, radix } => {
                self.numeric_to_string_radix_expr(operand, radix)
            }
            Rvalue::NumericFormat {
                method,
                operand,
                digits,
                digits_checked,
            } => {
                if *digits_checked {
                    self.checked_numeric_format_expr(*method, operand, digits.as_ref())
                } else {
                    self.numeric_format_expr(*method, operand, digits.as_ref())
                }
            }
            Rvalue::ParseIntRadix { operand, radix } => self.parse_int_radix_expr(operand, radix),
            Rvalue::PrimitiveCast { op, operand } => {
                self.primitive_cast_expr(*op, operand, dest_ty)
            }
            Rvalue::StringCase { op, operand } => self.string_case_expr(*op, operand, dest_ty),
            Rvalue::StringIsWellFormed { operand } => {
                self.string_well_formed_expr(operand, false, dest_ty)
            }
            Rvalue::StringToWellFormed { operand } => {
                self.string_well_formed_expr(operand, true, dest_ty)
            }
            Rvalue::StringNormalize { form, operand } => self.string_normalize_expr(*form, operand),
            Rvalue::StringNormalizeTo { operand, form } => {
                self.string_normalize_to_expr(operand, form)
            }
            Rvalue::UriTranscode { op, operand } => self.uri_transcode_expr(*op, operand),
            Rvalue::StringLocaleCompare { left, right } => {
                self.string_locale_compare_expr(left, right)
            }
            Rvalue::ObjectToStringTag { operand } => self.object_to_string_tag_expr(operand),
            Rvalue::PresentValue {
                value: held,
                message,
            } => self.present_value_expr(held, message, dest_ty),
            // `SmeltSymbol::description` answers the `Option<JsString>` an
            // optional string is.
            Rvalue::SymbolUnique { base } => {
                let base_text = self.operand_expr(base)?;
                Ok(RustExpr::chain(format!(
                    "SmeltSymbol::unique({base_text})",
                    base_text = base_text.delimited()
                )))
            }
            Rvalue::SymbolDescription { operand } => {
                let symbol = self.operand_expr(operand)?;
                Ok(symbol.postfix(".description()"))
            }
            // A registry symbol is identified by the spelling a literal
            // `Symbol.for(key)` folds to, built here from the run-time key.
            Rvalue::SymbolFor { key } => {
                let key_text = self.operand_expr(key)?;
                Ok(RustExpr::chain(format!(
                    "SmeltSymbol::registered(&{key_text})",
                    key_text = key_text.delimited()
                )))
            }
            Rvalue::SymbolDescribed { description, site } => {
                let description_text = self.operand_expr(description)?;
                let site_text = self.operand_expr(site)?;
                Ok(site_text.postfix(format!(
                    ".described(&{description_text})",
                    description_text = description_text.delimited()
                )))
            }
            // `Option<JsString>`, the optional string the op is typed as.
            Rvalue::SymbolKeyFor { operand } => {
                let symbol = self.operand_expr(operand)?;
                Ok(symbol.postfix(".registry_key()"))
            }
            Rvalue::StructuredClone {
                operand,
                typed: false,
                ..
            } => self.erased_structured_clone_expr(operand, dest_ty),
            Rvalue::StructuredClone {
                operand, can_throw, ..
            } => self.typed_structured_clone_expr(operand, *can_throw),
            Rvalue::StringTrim { side, operand } => self.string_trim_expr(*side, operand),
            Rvalue::NumberToLocaleString { operand, locale } => {
                let number_text = self.operand_expr(operand)?;
                let locale_text = match locale {
                    Some(tag) => format!(
                        "Some(&({}).to_string())",
                        self.operand_expr(tag)?.delimited()
                    ),
                    None => "None".to_owned(),
                };
                Ok(RustExpr::chain(format!(
                    "JsString::from(smelt_number_to_locale_string(({}) as f64, {locale_text}).as_str())",
                    number_text.delimited()
                )))
            }
            Rvalue::StringAffix {
                op,
                haystack,
                needle,
            } => self.string_affix_expr(*op, haystack, needle),
            Rvalue::StringSearch {
                op,
                haystack,
                needle,
                from_index,
            } => self.string_search_expr(*op, haystack, needle, from_index.as_ref(), dest_ty),
            Rvalue::StringReplace {
                op,
                haystack,
                pattern,
                replacement,
            } => self.string_replace_expr(*op, haystack, pattern, replacement),
            Rvalue::StringRemoveAffix {
                op,
                haystack,
                affix,
            } => self.string_remove_affix_expr(*op, haystack, affix),
            Rvalue::StringRepeat {
                operand,
                count,
                count_checked,
            } => {
                if *count_checked {
                    self.checked_string_repeat_expr(operand, count)
                } else {
                    self.string_repeat_expr(operand, count)
                }
            }
            Rvalue::StringFromCodes { kind, codes } => self.string_from_codes_expr(*kind, codes),
            Rvalue::StringPad {
                op,
                operand,
                target_len,
                pad,
            } => self.string_pad_expr(*op, operand, target_len, pad),
            Rvalue::StringPredicate { op, operand } => self.string_predicate_expr(*op, operand),
            Rvalue::RegexIsMatch { pattern, haystack } => {
                self.regex_is_match_expr(pattern, haystack)
            }
            Rvalue::RegexReplace {
                pattern,
                haystack,
                replacement,
                ..
            } => self.regex_replace_expr(pattern, haystack, replacement),
            Rvalue::RegexReplaceCallback {
                op,
                pattern,
                haystack,
                callback,
                args,
            } => self.regex_replace_callback_expr(*op, pattern, haystack, callback, args),
            Rvalue::RegexSplit { pattern, haystack } => self.regex_split_expr(pattern, haystack),
            Rvalue::RegexFind { pattern, haystack } => {
                self.regex_find_expr(pattern, haystack, dest_ty)
            }
            Rvalue::RegexExec { regex, haystack } => self.regex_exec_expr(regex, haystack, dest_ty),
            Rvalue::RegexTest { regex, haystack } => self.regex_test_expr(regex, haystack),
            Rvalue::RegexMatchAll { regex, haystack } => {
                self.regex_match_all_expr(regex, haystack, dest_ty)
            }
            Rvalue::StringCharAt { operand, index } => self.string_char_at_expr(operand, index),
            Rvalue::StringCharCodeAt { operand, index } => {
                self.string_char_code_at_expr(operand, index)
            }
            Rvalue::StringCodePointAt { operand, index } => {
                self.string_code_point_at_expr(operand, index)
            }
            Rvalue::StringContains {
                haystack,
                needle,
                from_index,
            } => self.string_contains_expr(haystack, needle, from_index.as_ref()),
            Rvalue::StringSlice {
                operand,
                start,
                end,
                kind,
            } => self.string_slice_expr(operand, start.as_ref(), end.as_ref(), *kind, dest_ty),
            Rvalue::ListContains { list, item } => {
                let text = self.list_contains_expr(list, item)?;
                let bool_ty = self.type_id(Type::Bool)?;
                self.rendered_at_type(&text, bool_ty, dest_ty, &self.render_scope())
            }
            Rvalue::SetContains { set, item } => {
                let found = self.set_contains_expr(set, item)?;
                let text = self.where_sought(set, item, found, &RustExpr::path("false"))?;
                let bool_ty = self.type_id(Type::Bool)?;
                self.rendered_at_type(&text, bool_ty, dest_ty, &self.render_scope())
            }
            Rvalue::SetDisjoint { left, right } => {
                let text = self.set_disjoint_expr(left, right)?;
                let bool_ty = self.type_id(Type::Bool)?;
                self.rendered_at_type(&text, bool_ty, dest_ty, &self.render_scope())
            }
            Rvalue::SetRelation { op, left, right } => {
                let text = self.set_relation_expr(*op, left, right)?;
                let bool_ty = self.type_id(Type::Bool)?;
                self.rendered_at_type(&text, bool_ty, dest_ty, &self.render_scope())
            }
            Rvalue::SetAdd { set, item } => self.set_add_expr(set, item, dest_ty),
            Rvalue::SetRemove { op, set, item } => self.set_remove_expr(*op, set, item, dest_ty),
            Rvalue::SetClear { set } => self.collection_clear_expr(set, dest_ty, "set"),
            Rvalue::SetUpdate { op, set, other } => self.set_update_expr(*op, set, other, dest_ty),
            Rvalue::SetCopy { set } => self.set_copy_expr(set, dest_ty),
            Rvalue::ListToSet { list } => self.list_to_set_expr(list, dest_ty),
            Rvalue::ListPairsToDict { list } => self.list_pairs_to_dict_expr(list, dest_ty),
            Rvalue::SetBinary { op, left, right } => {
                self.set_binary_expr(*op, left, right, dest_ty)
            }
            Rvalue::SetProjection { op, set } => self.set_projection_expr(*op, set, dest_ty),
            Rvalue::ListConcat { left, right } => {
                self.list_concat_at_dest_expr(left, right, dest_ty)
            }
            Rvalue::ListRepeat { list, count } => self.list_repeat_expr(list, count),
            Rvalue::PyStrCall { op, args } => self.py_str_call_expr(*op, args),
            Rvalue::PyNumericCall { op, args } => self.py_numeric_value_expr(*op, args),
            Rvalue::ConcatSpread { value } => self.concat_spread_expr(value),
            Rvalue::ListSearch {
                op,
                list,
                item,
                from_index,
            } => self.list_search_at_dest_expr(*op, list, item, from_index.as_ref(), dest_ty),
            Rvalue::Closure { id, .. } => self.closure_value_expr(*id, dest_ty),
            Rvalue::ClosureCall { callee, args } => {
                self.closure_call_rvalue_expr(callee, args, dest_ty)
            }
            Rvalue::ClosureCallSpread { callee, args } => {
                self.closure_call_spread_expr(callee, args, dest_ty)
            }
            Rvalue::ClosureCallRest { callee, items } => {
                self.closure_call_rest_expr(callee, items, dest_ty)
            }
            Rvalue::ErasedFunctionMethodCall {
                receiver,
                method,
                args,
            } => self.erased_function_method_call_expr(receiver, *method, args, dest_ty),
            Rvalue::ListCallback {
                op,
                walk,
                list,
                callback,
            } => self.list_callback_expr(*op, *walk, list, callback, dest_ty),
            Rvalue::ListFromLength {
                length,
                length_checked,
            } => self.list_from_length_expr(length, *length_checked, dest_ty),
            Rvalue::ListWithCapacity {
                capacity,
                capacity_checked,
            } => self.list_with_capacity_expr(capacity, *capacity_checked, dest_ty),
            Rvalue::ArrayLength { length } => self.checked_array_length_expr(length, dest_ty),
            Rvalue::ListFromLengthMap { length, callback } => {
                self.list_from_length_map_expr(length, callback, dest_ty)
            }
            Rvalue::ListReduce {
                list,
                initial,
                callback,
                from_right,
            } => self.list_reduce_expr(list, initial.as_ref(), callback, *from_right, dest_ty),
            Rvalue::ListSlice { list, start, end } => {
                self.list_slice_expr(list, start.as_ref(), end.as_ref(), dest_ty)
            }
            Rvalue::ListSplice {
                list,
                start,
                delete_count,
                items,
                mutate,
            } => self.list_splice_expr(list, start, delete_count.as_ref(), items, *mutate, dest_ty),
            Rvalue::ListResize {
                list,
                length,
                length_checked,
            } => self.list_resize_expr(list, length, *length_checked),
            Rvalue::ListVacate { list, index } => self.list_vacate_expr(list, index),
            Rvalue::ListFill {
                list,
                value: fill_value,
                start,
                end,
            } => self.list_fill_expr(list, fill_value, start.as_ref(), end.as_ref(), dest_ty),
            Rvalue::ListCopyWithin {
                list,
                target,
                start,
                end,
            } => self.list_copy_within_expr(list, target, start, end.as_ref(), dest_ty),
            Rvalue::ListWith {
                list,
                index,
                value: replacement,
            } => self.list_with_expr(list, index, replacement, dest_ty),
            Rvalue::ListFlat { list, depth } => self.list_flat_expr(list, depth.as_ref(), dest_ty),
            Rvalue::ListProjection { op, list } => self.list_projection_expr(*op, list, dest_ty),
            Rvalue::DictEntryPush {
                entry,
                item,
                absent,
            } => self.dict_entry_push_expr(entry, item, absent.as_deref(), dest_ty),
            Rvalue::ListPush { list, item } => self.list_push_expr(list, item, dest_ty),
            Rvalue::ListExtend { list, other } => self.list_extend_expr(list, other, dest_ty),
            Rvalue::ListInsert { list, index, item } => {
                self.list_insert_expr(list, index, item, dest_ty)
            }
            Rvalue::ListUnshift { list, items } => self.list_unshift_expr(list, items, dest_ty),
            Rvalue::ListReverse { list } => self.list_reverse_expr(list, dest_ty),
            Rvalue::ListClear { list } => self.collection_clear_expr(list, dest_ty, "list"),
            Rvalue::ListCopy { list } => self.list_copy_expr(list, dest_ty),
            Rvalue::TupleToList { tuple } => self.tuple_to_list_expr(tuple, dest_ty),
            Rvalue::ErasedIterableTake {
                value: source,
                count,
            } => {
                let present = RustExpr::chain(self.carrier_format(
                    self.carrier()?,
                    format_args!(
                        "smelt_not_null({}, \"array\")",
                        self.operand_expr(source)?.cloned_value().delimited()
                    ),
                ))
                .owned();
                let list = self.read_items(&present, *count)?;
                // Taken in place into an erased local, the items are an erased
                // array (same identity as the list just built).
                if matches!(self.mir.types.get(dest_ty), Some(Type::Unknown)) {
                    return Ok(RustExpr::chain(format!(
                        "IntoSmeltUnknown::into_smelt_unknown({})",
                        list.delimited()
                    )));
                }
                Ok(list)
            }
            Rvalue::ErasedIterate { value: source } => self.erased_iterate_expr(source, dest_ty),
            Rvalue::RequireList { value: source } => Ok(RustExpr::chain(self.carrier_format(
                self.carrier()?,
                format_args!("smelt_require_list({})", self.erase(source)?.delimited()),
            ))),
            Rvalue::ErasedArrayLike { value: source } => {
                let items = RustExpr::atom(self.carrier_format(
                    self.carrier()?,
                    format_args!("smelt_array_from({})", self.erase(source)?.delimited()),
                ));
                let unknown_ty = self.type_id(Type::Unknown)?;
                let list_ty = self.type_id(Type::List(unknown_ty))?;
                self.rendered_at_type(&items, list_ty, dest_ty, &self.render_scope())
            }
            Rvalue::ListToTuple { list } => self.list_to_tuple_expr(list, dest_ty),
            Rvalue::TupleToSet { tuple } => self.tuple_to_set_expr(tuple, dest_ty),
            Rvalue::ListCount { list, item } => self.list_count_expr(list, item, dest_ty),
            Rvalue::ListSum { list } => self.list_sum_expr(list, dest_ty),
            Rvalue::ListBoolFold { op, list } => self.list_bool_fold_expr(*op, list),
            Rvalue::ListSorted { list, key, reverse } => {
                self.list_sorted_expr(list, key.as_ref(), *reverse, dest_ty)
            }
            Rvalue::ListReversed { list } => self.list_reversed_expr(list, dest_ty),
            Rvalue::ListEnumerate { list } => self.list_enumerate_expr(list, dest_ty),
            Rvalue::ListZip { left, right } => self.list_zip_expr(left, right, dest_ty),
            Rvalue::ListRange { start, end, step } => {
                self.list_range_expr(start, end, step, dest_ty)
            }
            Rvalue::ListRandomChoice { list } => self.list_random_choice_expr(list, dest_ty),
            Rvalue::ListSort {
                list,
                comparator,
                key,
                reverse,
            } => self.list_sort_expr(list, comparator.as_ref(), key.as_ref(), *reverse, dest_ty),
            Rvalue::ListPop { list, .. } => self.list_pop_expr(list, dest_ty),
            Rvalue::ListShift { list } => self.list_shift_expr(list, dest_ty),
            Rvalue::TupleContains { tuple, item } => self.tuple_contains_expr(tuple, item),
            Rvalue::TupleIndex { tuple, index } => self.tuple_index_expr(tuple, *index, dest_ty),
            Rvalue::TupleSlice { tuple, start, end } => {
                self.tuple_slice_expr(tuple, *start, *end, dest_ty)
            }
            Rvalue::DictContainsKey { dict, key, lookup } => {
                let found = self.dict_contains_key_expr(dict, key, *lookup)?;
                self.where_sought(dict, key, found, &RustExpr::path("false"))
            }
            Rvalue::DictSet {
                dict,
                key,
                value: dict_value,
            } => self.dict_set_expr(dict, key, dict_value, dest_ty),
            Rvalue::DictRemoveKey { dict, key, throws } => {
                let removed = self.dict_remove_key_expr((dict, key), *throws, dest_ty)?;
                // `delete` answers `true` for a key the object never had.
                let is_map = matches!(
                    self.mir.types.get(self.operand_ty(dict)?),
                    Some(Type::JsMap(..))
                );
                let absent = RustExpr::path(if is_map { "false" } else { "true" });
                self.where_sought(dict, key, removed, &absent)
            }
            Rvalue::DictGet { dict, key, default } => {
                let read = |ty| {
                    let found = self.dict_get_expr(dict, key, default.as_ref(), ty)?;
                    let absent = match default {
                        Some(given) => self.value_at_type(given, ty)?,
                        None => self.absent_value_at(ty, smelt_hir::Absence::Undefined)?,
                    };
                    self.where_sought(dict, key, found, &absent)
                };
                let held = if default.is_none() {
                    self.held_entry_expr(dict, key, dest_ty, read)?
                } else {
                    None
                };
                held.map_or_else(|| read(dest_ty), Ok)
            }
            Rvalue::DictSetDefault { dict, key, default } => {
                self.dict_setdefault_expr(dict, key, default, dest_ty)
            }
            Rvalue::DictClear { dict } => self.collection_clear_expr(dict, dest_ty, "dict"),
            Rvalue::PyMemoContains {
                key,
                cache,
                value_ty,
            } => self.py_memo_expr(
                py_memo::PyMemoAccess::Contains,
                cache.capacity.is_some(),
                key,
                *value_ty,
                dest_ty,
            ),
            Rvalue::PyMemoGet {
                key,
                cache,
                value_ty,
            } => self.py_memo_expr(
                py_memo::PyMemoAccess::Get,
                cache.capacity.is_some(),
                key,
                *value_ty,
                dest_ty,
            ),
            Rvalue::PyMemoStore {
                key,
                value: stored,
                cache,
                value_ty,
            } => self.py_memo_expr(
                py_memo::PyMemoAccess::Store(stored),
                cache.capacity.is_some(),
                key,
                *value_ty,
                dest_ty,
            ),
            Rvalue::DictPop { dict, key, default } => {
                self.dict_pop_expr(dict, key, default.as_ref(), dest_ty)
            }
            Rvalue::DictUpdate { dict, other } => self.dict_update_expr(dict, other, dest_ty),
            Rvalue::DictAssign {
                target,
                sources,
                merge,
            } => self.dict_assign_expr(target, sources, merge, dest_ty),
            Rvalue::CallableObjectAssign {
                callable,
                props,
                spreads,
            } => self.callable_object_assign_expr(callable, props, spreads, dest_ty),
            Rvalue::DictCopy { dict } => self.dict_copy_expr(dict, dest_ty),
            Rvalue::RecordSpread {
                entries,
                copies,
                sources,
                written,
            } => self.record_spread_expr(entries, copies, (sources, written), dest_ty),
            Rvalue::DictProjection { op, dict } => self.dict_projection_expr(*op, dict),
            Rvalue::CollectionIterator {
                op,
                set,
                checked,
                collection,
            } => self.collection_iterator_expr(*op, *set, *checked, collection),
            Rvalue::ListIterator { op, list } => self.list_iterator_expr(*op, list, dest_ty),
            // The steps of a built-in iterator, which cannot throw.
            Rvalue::GeneratorNext { builtin: true, .. }
            | Rvalue::GeneratorCollect { builtin: true, .. }
            | Rvalue::GeneratorTake { builtin: true, .. } => {
                self.builtin_iterator_step_expr(value, dest_ty)
            }
            Rvalue::RemovalCount { object } => Ok(self
                .operand_borrow_expr(object)?
                .postfix(".removal_count()")),
            Rvalue::EnumeratedKeyKept { object, key, since } => {
                self.enumerated_key_kept_expr(object, key, since.as_ref())
            }
            Rvalue::WalkGoesOn { position } => Ok(RustExpr::loose(format!(
                "{} != usize::MAX",
                self.operand_expr(position)?.as_binary_operand()
            ))),
            Rvalue::CollectionNext {
                collection,
                after,
                unwritten,
                ..
            } => self.collection_next_expr(collection, after.as_ref(), *unwritten),
            Rvalue::CollectionAt {
                op,
                set,
                collection,
                index,
                unwritten,
            } => self.collection_at_expr(*op, *set, collection, index, *unwritten),
            Rvalue::StringSplit {
                haystack,
                separator,
                limit,
            } => self.string_split_expr(haystack, separator, limit.as_ref(), dest_ty),
            Rvalue::StringChars { haystack } => self.string_chars_expr(haystack, dest_ty),
            Rvalue::PyStrByteLen { text } => self.py_str_byte_len_expr(text),
            Rvalue::PyStrCharAt { text, byte } => self.py_str_char_at_expr(text, byte),
            Rvalue::PyStrSlice { text, start, end } => {
                self.py_str_slice_expr(text, start.as_ref(), end.as_ref())
            }
            Rvalue::StringJoin { items, separator } => self.string_join_expr(items, separator),
            Rvalue::JsonStringify {
                value: json_value,
                replacer,
            } => self.json_stringify_expr(json_value, replacer.as_ref(), dest_ty),
            Rvalue::HttpGetText { url } => self.http_get_expr(url),
            Rvalue::GlobalGet { global } => self.global_get_expr(*global),
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => self.global_set_expr(*global, stored, dest_ty),
            Rvalue::GlobalTextPush { global, piece } => Ok(RustExpr::atom(format!(
                "{{ {} }}",
                self.global_text_push_statement(*global, piece)?
            ))),
            Rvalue::DateNow => self.date_now_expr(dest_ty),
            Rvalue::DateSetNow { timestamp } => self.date_set_now_expr(timestamp, dest_ty),
            Rvalue::DateResetNow => self.date_reset_now_expr(dest_ty),
            Rvalue::DateTimezoneOffset { timestamp_ms } => {
                self.date_timezone_offset_expr(timestamp_ms)
            }
            Rvalue::DateSetTimezoneOffset { offset } => {
                self.date_set_timezone_offset_expr(offset, dest_ty)
            }
            Rvalue::DateResetTimezoneOffset => self.date_reset_timezone_offset_expr(dest_ty),
            Rvalue::TestRuntimeCheck { check, args } => self.test_runtime_check_expr(check, args),
            Rvalue::FastCheckNamespace => {
                let unknown_ty = self.type_id(Type::Unknown)?;
                let namespace = RustExpr::chain("smelt_fast_check_namespace()");
                self.rendered_at_type(&namespace, unknown_ty, dest_ty, &self.render_scope())
            }
            Rvalue::FastCheckRun { .. } => Err(EmitError::new(
                "a property run is a fallible call terminator",
            )),
            Rvalue::VitestMockFn { implementation } => {
                self.vitest_mock_fn_expr(implementation.as_ref())
            }
            Rvalue::VitestMockCalledTimes { mock, count } => {
                self.vitest_mock_called_times_expr(mock, count)
            }
            Rvalue::VitestMockCalledWith { mock, args, last } => {
                self.vitest_mock_called_with_expr(mock, args, *last)
            }
            Rvalue::VitestRestoreAllMocks => {
                Ok(RustExpr::chain("smelt_vitest_restore_all_mocks()"))
            }
            Rvalue::VitestSpyOn { target, name } => self.vitest_spy_on_expr(target, name),
            Rvalue::VitestAsymmetricEqual {
                actual,
                expected,
                strict,
            } => self.vitest_asymmetric_equal_expr(actual, expected, *strict),
            Rvalue::VitestMockLastResolvedWith { mock, expected } => {
                self.vitest_mock_last_resolved_with_expr(mock, expected)
            }
            Rvalue::DateTimezoneContext { timezone } => self.date_timezone_context_expr(timezone),
            Rvalue::DateToIsoString { timestamp_ms } => self.date_to_iso_string_expr(timestamp_ms),
            Rvalue::DateToString {
                style,
                timestamp_ms,
            } => self.date_to_string_expr(*style, timestamp_ms),
            Rvalue::DateToUtcString { timestamp_ms } => self.date_to_utc_string_expr(timestamp_ms),
            Rvalue::JsonIndent { text, space } => self.json_indent_expr(text, space),
            Rvalue::ConsoleText {
                directive,
                value: argument,
            } => self.console_directive(*directive, argument),
            Rvalue::DateFromParts { zone, parts } => {
                let text = self.date_from_parts_expr(*zone, parts)?;
                self.date_timestamp_result_expr(&text, dest_ty)
            }
            Rvalue::DateFromValue { value: date_value } => {
                let text = self.date_timestamp_expr(date_value)?;
                self.date_timestamp_result_preserving_receiver_expr(&text, dest_ty, date_value)
            }
            Rvalue::DateGetPart {
                part,
                zone,
                timestamp_ms,
            } => self.date_get_part_expr(*part, *zone, timestamp_ms),
            Rvalue::DateSetPart {
                part,
                zone,
                timestamp_ms,
                values,
            } => {
                let text = self.date_set_part_expr(*part, *zone, timestamp_ms, values)?;
                self.date_setter_result_expr(&text, dest_ty, timestamp_ms)
            }
            // A guard is fallible: it is a call terminator (`fallible_op`).
            Rvalue::ObjectIntegrityGuard { .. } => Err(EmitError::new(
                "an integrity guard is emitted as a call terminator",
            )),
            Rvalue::ObjectIntegritySet { object, op } => self.integrity_set_expr(object, *op),
            Rvalue::ObjectIntegrityTest { object, op } => self.integrity_test_expr(object, *op),
            Rvalue::WeakCollection { collection } => {
                let collection_text = self.operand_expr(collection)?;
                Ok(RustExpr::chain(format!(
                    "{collection}.into_weak()",
                    collection = collection_text.tight()
                )))
            }
            Rvalue::DateSetTime { date, time_ms } => {
                let text = self.date_timestamp_expr(time_ms)?;
                self.date_setter_result_expr(&text, dest_ty, date)
            }
            Rvalue::UrlField { field, url } => self.url_field_expr(*field, url),
            Rvalue::BlobFromParts {
                parts,
                blob_type,
                name,
                last_modified,
            } => self.blob_new_expr(parts, blob_type, name.as_ref(), last_modified.as_ref()),
            Rvalue::BlobOp { op, blob, args } => self.blob_op_expr(*op, blob, args, dest_ty),
            Rvalue::HostConstruct { class_name, args } => {
                self.host_construct_expr(class_name, args, dest_ty)
            }
            Rvalue::BuiltinNamespace { name } => self.builtin_namespace_expr(name, dest_ty),
            Rvalue::UnmodeledImport => {
                let unknown_ty = self.type_id(Type::Unknown)?;
                let stub = self.carrier_expr(
                    self.carrier()?,
                    &RustExpr::chain("smelt_unmodeled_import()"),
                );
                self.rendered_at_type(&stub, unknown_ty, dest_ty, &self.render_scope())
            }
            Rvalue::ArgumentsObject { fixed, rest } => {
                self.arguments_object_expr(fixed, rest.as_ref(), dest_ty)
            }
            Rvalue::HostGlobalRead { class } => self.host_global_read_expr(*class, dest_ty),
            Rvalue::HostGlobalWrite {
                class,
                value: stored,
            } => self.host_global_write_expr(*class, stored, dest_ty),
            Rvalue::HostGlobalPresent { class } => self.host_global_present_expr(*class),
            Rvalue::Await(operand) => self.await_rvalue_expr(operand, dest_ty),
            Rvalue::AsyncOp { op, args } => self.async_rvalue_expr(*op, args, dest_ty),
        }
    }
}

/// Whether `value` is a host API call (URLs, headers, bodies, form data,
/// blobs, crypto, text codecs, the environment, files) or a formatting
/// operation (number radix and fixed-point text, dates, `toString` tags)
/// whose string results are UTF-8 `String`s built by Rust formatting.
fn rvalue_answers_host_text(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::CryptoOp { .. }
            | Rvalue::HostModuleCall { .. }
            | Rvalue::FormDataOp { .. }
            | Rvalue::UrlSearchParamsOp { .. }
            | Rvalue::UrlOp { .. }
            | Rvalue::TextDecoderOp { .. }
            | Rvalue::TextEncoderOp { .. }
            | Rvalue::ProcessEnvRead { .. }
            | Rvalue::ServerResponseOp { .. }
            | Rvalue::RequestOp { .. }
            | Rvalue::ResponseOp { .. }
            | Rvalue::HeadersOp { .. }
            | Rvalue::HttpGetText { .. }
            | Rvalue::UrlField { .. }
            | Rvalue::BlobOp { .. }
            | Rvalue::NumericToStringRadix { .. }
            | Rvalue::NumericFormat { .. }
            | Rvalue::ObjectToStringTag { .. }
            | Rvalue::DateToIsoString { .. }
            | Rvalue::DateToString { .. }
            | Rvalue::DateToUtcString { .. }
    )
}

impl FunctionEmitter<'_> {
    /// A host call's `text` at the JavaScript string destination `dest_ty`.
    ///
    /// Host internals answer UTF-8 `String`; a JavaScript string is a
    /// `JsString`, so the result is transcoded at this edge (`JsString::from`,
    /// mapped through an `Option`). A result that is already a `JsString`
    /// passes through `From`'s identity impl unchanged, so the adapter is
    /// sound whichever a host emitter produced. Other destinations are left
    /// alone.
    fn host_text_at_type(&self, text: RustExpr, dest_ty: TypeId) -> RustExpr {
        match self.mir.types.get(dest_ty) {
            Some(Type::String) => {
                RustExpr::chain(format!("JsString::from({text})", text = text.delimited()))
            }
            Some(Type::Optional(inner, _)) if self.mir.types.get(*inner) == Some(&Type::String) => {
                RustExpr::atom(format!(
                    "({text}).map(JsString::from)",
                    text = text.delimited()
                ))
            }
            _ => text,
        }
    }
}
