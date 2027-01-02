//! Emission of Python exception values: construction, the `except` match, and
//! the class-chain literal both of them name.
//!
//! Every Python exception is one `SmeltPyException` (see the runtime's
//! `py_exception.rs`): an `except` matches class names the frontend resolved,
//! and the instance of a user exception class travels inside it, recovered by
//! a checked downcast (`docs/design/python-exceptions.md`).

use crate::rust::RustExpr;
use smelt_hir::{Step, Symbol, Type, TypeId};
use smelt_mir::Operand;

use super::{EmitError, FunctionEmitter, Need};

/// The name `repr` shows a user exception class under, with its module's.
pub(in crate::emitter) fn shown_exception_class(class: &smelt_mir::MirClass) -> Option<Symbol> {
    class.protocols.iter().find_map(|protocol| {
        if let smelt_mir::MirClassProtocol::PyException { shown, .. } = protocol {
            Some(*shown)
        } else {
            None
        }
    })
}

/// The runtime's value for the exception class with the `chain` literal, shown
/// as `shown` when it is not a builtin one.
pub(in crate::emitter) fn exception_class_literal(chain: &str, shown: Option<&str>) -> String {
    let name = shown.unwrap_or_default();
    format!("SmeltPyExceptionClass {{ classes: {chain}, shown: {name:?} }}")
}

/// The exception that `instance`, of a user exception class, is. It shares the
/// instance.
pub(super) fn exception_of_instance(instance: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "SmeltPyException::from_instance(::std::rc::Rc::new({}))",
        instance.cloned_value().delimited()
    ))
}

impl FunctionEmitter<'_> {
    /// `SmeltPyRepr::py_str(&value)` or `py_repr`: Python's `str` or `repr`
    /// of a value whose type the runtime's `SmeltPyRepr` writes. The type
    /// argument writes the text of a value that is, or holds, one of a type
    /// parameter (`SmeltPyTyped::smelt_str`).
    pub(super) fn py_text_expr(&self, value: &Operand, repr: bool) -> Result<RustExpr, EmitError> {
        if let Some(typed) = self.type_argument_text(value, repr)? {
            return Ok(typed);
        }
        if !self.type_has_py_repr(self.operand_ty(value)?) {
            return Err(EmitError::new(
                "Python str()/repr() of a value with no Python text",
            ));
        }
        let method = if repr { "py_repr" } else { "py_str" };
        let text = self.operand_borrow_expr(value)?;
        Ok(RustExpr::atom(format!(
            "SmeltPyRepr::{method}({text})",
            text = text.looked_at().delimited()
        )))
    }

    /// The text of a value that is, or holds, one of a type parameter, written
    /// by the type argument; `None` for a value whose own type writes it.
    fn type_argument_text(
        &self,
        value: &Operand,
        repr: bool,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.text_needs_type_argument(self.operand_ty(value)?) {
            return Ok(None);
        }
        let method = if repr { "smelt_repr" } else { "smelt_str" };
        // As a method call, for a value a closure captured by reference too.
        Ok(Some(
            self.operand_borrow_expr(value)?
                .postfix(format!(".{method}()")),
        ))
    }

    /// Whether only the type argument knows the Python text of a `ty`.
    pub(super) fn text_needs_type_argument(&self, ty: TypeId) -> bool {
        !self.type_has_py_repr(ty)
            && self.context.demand().has(Need::PyTypedParams)
            && self.holds_type_param(ty)
    }

    /// One constructor argument an exception keeps, as its `str` and `repr`.
    fn py_exception_arg_text(&self, arg: &Operand, value: &RustExpr) -> Result<String, EmitError> {
        if self.text_needs_type_argument(self.operand_ty(arg)?) {
            return Ok(value.postfix(".smelt_exception_arg()").into_string());
        }
        Ok(format!(
            "SmeltPyException::arg({})",
            value.looked_at().delimited()
        ))
    }

    /// `json.dumps(value)`: the runtime's `SmeltPyJson` encoding of the value
    /// at its own static type (`runtime/py_repr.rs`), never through the
    /// erased carrier, which cannot tell an `int` from a `float`. With an
    /// `indent`, the one-line text is laid out by `smelt_py_json_indent`.
    /// `options` are `sort_keys=` and `ensure_ascii=`, where they are not the
    /// default. A `refusable` value gives a `Result`.
    pub(super) fn py_json_dumps_expr(
        &self,
        value: &Operand,
        indent: Option<&Operand>,
        options: [Option<&Operand>; 2],
        refusable: bool,
    ) -> Result<RustExpr, EmitError> {
        let option = |given: Option<&Operand>, default: &str| {
            given.map_or_else(
                || Ok(default.to_owned()),
                |flag| Ok::<_, EmitError>(self.operand_expr(flag)?.delimited().into()),
            )
        };
        let encoder = match (options, refusable) {
            ([None, None], true) => "smelt_py_json_try_dumps".to_owned(),
            ([None, None], false) => "smelt_py_json_dumps".to_owned(),
            ([sort_keys, ensure_ascii], _) => format!(
                "SmeltPyJsonText::with({}, {}).{}",
                option(sort_keys, "false")?,
                option(ensure_ascii, "true")?,
                if refusable { "try_dumps" } else { "dumps" }
            ),
        };
        let ty = self.operand_ty(value)?;
        if !self.type_has_py_json(ty) {
            return Err(EmitError::new(format!(
                "json.dumps() of a value with no Python JSON form, got {}",
                self.rendered_type(ty)?
            )));
        }
        let text = self.operand_borrow_expr(value)?;
        let dumped = format!("{encoder}({text})", text = text.looked_at().delimited());
        let Some(indent_operand) = indent else {
            return Ok(RustExpr::atom(dumped));
        };
        let levels = self.operand_borrow_expr(indent_operand)?;
        Ok(RustExpr::atom(if refusable {
            format!(
                "{dumped}.map(|smelt_text| smelt_py_json_indent(&smelt_text, {indent}))",
                indent = levels.looked_at().delimited()
            )
        } else {
            format!(
                "smelt_py_json_indent(&{dumped}, {indent})",
                indent = levels.looked_at().delimited()
            )
        }))
    }

    /// Whether `ty` is a union whose enum gets a `SmeltPyJson` impl: a program
    /// that writes JSON and members that all have one.
    pub(in crate::emitter) fn union_has_py_json(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Union(_))) && self.type_has_py_json(ty)
    }

    /// Whether a value of type `ty` has a `SmeltPyJson` impl: Python's
    /// scalars, `None`, and lists, tuples and hash-map dicts of such values,
    /// with `str`, `int`, `float` or `bool` keys.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn type_has_py_json(&self, ty: TypeId) -> bool {
        !self.mir.types.search(ty, |part, kind| match kind {
            Type::Int
            | Type::PyInt
            | Type::Float
            | Type::Bool
            | Type::PyStr
            | Type::String
            | Type::Variants(_)
            | Type::PyValue
            | Type::None(_) => Step::Past,
            Type::Optional(..) | Type::List(_) => Step::Into,
            Type::Tuple(items) => Step::found_or_into(items.len() > 12),
            Type::Union(_) => self
                .concrete_union_members(part)
                .filter(|_| self.context.demand().has(Need::PyJsonDumps))
                .map_or(Step::Found, Step::each),
            Type::Class { .. } if self.is_data_enum_type(part) => Step::Past,
            Type::Class { .. } => self
                .py_tuple_item(part)
                .map_or(Step::Found, |item| Step::Each(vec![item])),
            Type::Dict(key, value) => {
                let writes_key = if self.dict_uses_js_key_map(*key) {
                    self.is_data_enum_type(*key)
                } else {
                    matches!(
                        self.mir.types.get(*key),
                        Some(
                            Type::PyStr
                                | Type::String
                                | Type::Int
                                | Type::PyInt
                                | Type::Float
                                | Type::Bool
                        )
                    )
                };
                if writes_key {
                    Step::Each(vec![*value])
                } else {
                    Step::Found
                }
            }
            _ => Step::Found,
        })
    }

    /// Whether `ty` is an `IntEnum` or a `StrEnum`, whose members are written as
    /// their value.
    fn is_data_enum_type(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { name, .. })
            if self.mir.class_named(*name).is_some_and(|class| crate::int_enums::enum_data(class).is_some()))
    }

    /// Whether `ty` is a Python exception, rendered as `SmeltPyException`.
    pub(super) fn is_py_exception_type(&self, ty: TypeId) -> bool {
        self.py_stdlib_class_of(ty) == Some(smelt_stdlib::StdlibClass::PyException)
    }

    /// Whether `ty` is a Python exception's `args` (`SmeltPyExceptionArgs`) or
    /// a `StopIteration`'s `value` (`SmeltPyExceptionArg`): a value with no
    /// static type that offers its `str` (its `Display`) and `repr` only.
    ///
    /// So are its class and its traceback, as values, and an instance of a class
    /// of the library table (`pathlib.Path`).
    pub(super) fn is_py_exception_args_type(&self, ty: TypeId) -> bool {
        matches!(
            self.py_stdlib_class_of(ty),
            Some(
                smelt_stdlib::StdlibClass::PyExceptionArgs
                    | smelt_stdlib::StdlibClass::PyExceptionValue
                    | smelt_stdlib::StdlibClass::PyExceptionClass
                    | smelt_stdlib::StdlibClass::PyTraceback
                    | smelt_stdlib::StdlibClass::PyLibrary(_)
            )
        )
    }

    /// The `&'static [&'static str]` literal of the tags of `classes`
    /// ([`crate::class_identity::class_tag`]).
    pub(in crate::emitter) fn py_class_tags_literal(&self, classes: &[Symbol]) -> String {
        let tags = classes
            .iter()
            .map(|class| crate::class_identity::identity_literal(self.mir, *class))
            .collect::<Vec<_>>();
        format!("&[{}]", tags.join(", "))
    }

    /// The exception class whose chain is `classes`, as a value.
    pub(super) fn py_exception_class_expr(
        &self,
        classes: &[Symbol],
    ) -> Result<RustExpr, EmitError> {
        let shown = classes
            .first()
            .and_then(|class| self.mir.class_named(*class))
            .and_then(shown_exception_class)
            .map(|name| self.symbol_name(name))
            .transpose()?;
        let chain = self.py_class_tags_literal(classes);
        Ok(RustExpr::atom(exception_class_literal(&chain, shown)))
    }

    /// `SmeltPyException::new(chain, args)`: an instance of the class whose
    /// chain is `classes`, keeping each argument's `str` and `repr`.
    pub(super) fn py_exception_new_expr(
        &self,
        classes: &[Symbol],
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let chain = self.py_class_tags_literal(classes);
        let arg_texts = args
            .iter()
            .map(|arg| self.py_exception_arg_text(arg, &self.operand_expr(arg)?))
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(RustExpr::atom(format!(
            "SmeltPyException::new({chain}, vec![{}])",
            arg_texts.join(", ")
        )))
    }

    /// Whether the `except` clause naming `classes` catches `exception`.
    pub(super) fn py_exception_caught_by_expr(
        &self,
        exception: &Operand,
        classes: &[Symbol],
        catches_unclassified: bool,
    ) -> Result<RustExpr, EmitError> {
        let exception_text = self.operand_expr(exception)?;
        let names = self.py_class_tags_literal(classes);
        Ok(exception_text.postfix(format!(".caught_by({names}, {catches_unclassified})")))
    }

    /// `SmeltPyExceptionArgs::new(..)`: the `args` `BaseException.__init__`
    /// stores, each argument kept as its `str` and `repr`; `of_os_error(..)` where
    /// `OSError.__init__` reads what a system call told in them.
    pub(super) fn py_exception_args_new_expr(
        &self,
        args: &[Operand],
        of_os_error: bool,
    ) -> Result<RustExpr, EmitError> {
        let arg_texts = args
            .iter()
            .map(|arg| self.py_exception_arg_text(arg, &self.operand_borrow_expr(arg)?))
            .collect::<Result<Vec<_>, EmitError>>()?;
        let constructor = if of_os_error && args.len() > 1 {
            "of_os_error"
        } else {
            "new"
        };
        Ok(RustExpr::atom(format!(
            "SmeltPyExceptionArgs::{constructor}(vec![{}])",
            arg_texts.join(", ")
        )))
    }

    /// `SmeltPyException::from_instance(..)`: the exception a `raise` of an
    /// instance of a user exception class raises, sharing the instance.
    pub(super) fn py_exception_from_instance_expr(
        &self,
        instance: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let instance_text = self.operand_borrow_expr(instance)?;
        Ok(exception_of_instance(&instance_text))
    }

    /// Whether `ty` is an exception class the program declares.
    pub(super) fn is_user_exception(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { name, .. })
        if self.mir.class_named(*name).is_some_and(|class| {
            class.protocols.iter().any(|protocol| {
                matches!(protocol, smelt_mir::MirClassProtocol::PyException { .. })
            })
        }))
    }

    /// The instance of exception class `class` that the caught `exception`
    /// carries: one checked downcast per concrete class a `class` handle can
    /// hold (the class itself and, for a polymorphic class, each descendant).
    pub(super) fn py_exception_instance_expr(
        &self,
        exception: &Operand,
        class: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let exception_text = self.operand_borrow_expr(exception)?;
        Ok(RustExpr::atom(format!(
            "SmeltPyException::instance_as({}, {})",
            exception_text.looked_at().delimited(),
            self.py_exception_downcast(class)?
        )))
    }

    /// The closure that finds the instance of `class` in the storage of an
    /// exception's.
    pub(in crate::emitter) fn py_exception_downcast(
        &self,
        class: Symbol,
    ) -> Result<String, EmitError> {
        let handle = self.type_rust_name(class)?;
        let concrete = if self.context.is_polymorphic_class(class) {
            crate::class_polymorphism::concrete_classes(
                self.mir,
                self.context.polymorphic_classes(),
                class,
            )
        } else {
            vec![class]
        };
        let mut body = String::new();
        for candidate in concrete {
            let inner = format!("{}Inner", self.type_rust_name(candidate)?);
            body.push_str(&format!(
                "let smelt_any = match smelt_any.downcast::<::std::cell::RefCell<{inner}>>() {{ Ok(smelt_cell) => return Some({handle}(smelt_cell)), Err(smelt_other) => smelt_other }}; "
            ));
        }
        Ok(format!("|smelt_any| {{ {body}let _ = smelt_any; None }}"))
    }
}
