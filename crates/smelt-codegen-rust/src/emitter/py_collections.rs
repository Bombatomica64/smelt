//! Emission of Python's `collections` containers (`deque`, `Counter`,
//! `defaultdict`, `OrderedDict`), of the `range` a loop walks, of a tuple of
//! any length, which renders as `SmeltPyTuple<T>` (`py_tuple.rs`), and of a
//! `frozenset`, which renders as `SmeltPyFrozenSet<S>` (`py_frozen_set.rs`),
//! and of a view of a dictionary, `SmeltPyView<T>` (`py_dict_view.rs`).
//!
//! Each container is a concrete generic runtime type (`smelt-runtime`'s
//! `py_collections.rs`): `deque[T]` renders as `SmeltPyDeque<T>`, `Counter[K]`
//! as `SmeltPyCounter<K>`, and the two mappings as `SmeltPyDefaultDict<K, V>`
//! and `SmeltPyOrderedDict<K, V>`. The frontend has already proved every
//! operand's type, so an operation is one method call on the receiver: the
//! variant names the method ([`PyCollectionMethod::rust_name`]), a key the
//! method only reads is passed by reference, and every other operand by value.
//! A fallible method returns `Result` and is rendered as a propagating call by
//! the fallible-op path; the rest are plain assignments.

use smelt_hir::{PyCollectionCtor, PyCollectionMethod, Symbol, Type, TypeId};
use smelt_mir::Operand;
use smelt_stdlib::StdlibClass;

use super::{EmitError, FunctionEmitter, RustExpr};

impl FunctionEmitter<'_> {
    /// The runtime type a `collections` class symbol renders as, if `name` is
    /// one of the four containers, a `range`, a tuple of any length or a
    /// `frozenset`.
    pub(super) fn py_collection_rust_name(
        &self,
        name: Symbol,
    ) -> Result<Option<&'static str>, EmitError> {
        Ok(match self.stdlib_class_of_symbol(name)? {
            Some(StdlibClass::PyDeque) => Some("SmeltPyDeque"),
            Some(StdlibClass::PyCounter) => Some("SmeltPyCounter"),
            Some(StdlibClass::PyDefaultDict) => Some("SmeltPyDefaultDict"),
            Some(StdlibClass::PyOrderedDict) => Some("SmeltPyOrderedDict"),
            Some(StdlibClass::PyRange) => Some("SmeltPyRange"),
            Some(StdlibClass::PyRangeObject) => Some("SmeltPyRangeObject"),
            Some(StdlibClass::PyTuple) => Some("SmeltPyTuple"),
            Some(StdlibClass::PyFrozenSet) => Some("SmeltPyFrozenSet"),
            Some(StdlibClass::PyDictView) => Some("SmeltPyView"),
            _ => None,
        })
    }

    /// The item type of `ty`, when it is a Python tuple of any length.
    pub(super) fn py_tuple_item(&self, ty: TypeId) -> Option<TypeId> {
        match self.py_collection_class(ty) {
            Ok((StdlibClass::PyTuple, args)) => args.first().copied(),
            _ => None,
        }
    }

    /// The class and type arguments of a `collections` container type.
    fn py_collection_class(&self, ty: TypeId) -> Result<(StdlibClass, Vec<TypeId>), EmitError> {
        if let Some(Type::Class { name, args }) = self.mir.types.get(ty)
            && let Some(class) = self.stdlib_class_of_symbol(*name)?
            && matches!(
                class,
                StdlibClass::PyDeque
                    | StdlibClass::PyCounter
                    | StdlibClass::PyDefaultDict
                    | StdlibClass::PyOrderedDict
                    | StdlibClass::PyRange
                    | StdlibClass::PyRangeObject
                    | StdlibClass::PyTuple
                    | StdlibClass::PyFrozenSet
                    | StdlibClass::PyDictView
            )
        {
            return Ok((class, args.clone()));
        }
        Err(EmitError::new(
            "internal: a Python collection operation needs a deque, Counter, defaultdict, OrderedDict, range, tuple, frozenset or view receiver",
        ))
    }

    /// Whether a loop over `collection` asks it for its next step
    /// (`smelt_walk_on`): a container of `collections` or a view, which know
    /// themselves what ends the loop.
    pub(super) fn steps_itself(&self, collection: &Operand) -> Result<bool, EmitError> {
        Ok(self
            .py_collection_class(self.operand_ty(collection)?)
            .is_ok())
    }

    /// Whether `ty` is a `collections` container whose `repr` the runtime
    /// writes: every type argument has a Python `repr` of its own.
    pub(super) fn py_collection_has_repr(&self, ty: TypeId, params: &[Symbol]) -> bool {
        self.py_collection_class(ty).is_ok_and(|(class, args)| {
            class != StdlibClass::PyRange
                && args
                    .iter()
                    .all(|arg| self.type_has_py_repr_where(*arg, params))
        })
    }

    /// `<Container<..>>::new(..)`: a new container of the destination type.
    ///
    /// The type is spelled from the destination so an empty initial list
    /// (`deque()`) still names its element type. A `defaultdict` factory is
    /// wrapped in a `move` closure that calls it, which accepts a bare closure
    /// and a shared `Rc<dyn Fn>` alike.
    pub(super) fn py_collection_new_expr(
        &self,
        ctor: PyCollectionCtor,
        args: &[Operand],
        dest_ty: Option<TypeId>,
    ) -> Result<(RustExpr, TypeId), EmitError> {
        let ty = dest_ty.ok_or_else(|| {
            EmitError::new("internal: a Python collection constructor needs its destination type")
        })?;
        self.py_collection_class(ty)?;
        let container = self.rendered_type(ty)?;
        let mut rendered = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            rendered.push(match (ctor, index) {
                (PyCollectionCtor::DefaultDict, 0) => {
                    if self.operand_closure_can_throw(arg)? {
                        return Err(EmitError::new(
                            "a defaultdict factory that can raise is not supported",
                        ));
                    }
                    format!(
                        "{{ let smelt_factory = {factory}; move || (smelt_factory)() }}",
                        factory = self.operand_expr(arg)?.delimited()
                    )
                }
                (PyCollectionCtor::Deque, 1) => self.py_collection_optional_int(arg)?,
                (PyCollectionCtor::DefaultDict, 1)
                | (PyCollectionCtor::Range | PyCollectionCtor::RangeChecked, _) => {
                    self.operand_borrow_expr(arg)?.looked_at().into_string()
                }
                _ => self.operand_expr(arg)?.delimited().to_owned(),
            });
        }
        // Only a generic type needs the brackets to be named in a path.
        let path = if container.contains('<') {
            format!("<{container}>")
        } else {
            container.to_string()
        };
        Ok((
            RustExpr::atom(format!(
                "{path}::{}({})",
                ctor.rust_name(),
                rendered.join(", ")
            )),
            ty,
        ))
    }

    /// `receiver.method(args)` for one container method, and the type the
    /// call answers.
    pub(super) fn py_collection_op_expr(
        &self,
        method: PyCollectionMethod,
        receiver: &Operand,
        args: &[Operand],
    ) -> Result<(RustExpr, TypeId), EmitError> {
        let receiver_ty = self.operand_ty(receiver)?;
        let source_ty = self.py_collection_result_ty(method, receiver_ty)?;
        let (class, items) = self.py_collection_class(receiver_ty)?;
        let receiver_text = self.operand_borrow_expr(receiver)?;
        let mut rendered = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            rendered.push(if index == 0 && method.first_arg_by_ref() {
                self.operand_borrow_expr(arg)?.looked_at().into_string()
            } else if matches!(
                method,
                PyCollectionMethod::MostCommon | PyCollectionMethod::Slice
            ) {
                self.py_collection_optional_int(arg)?
            } else if self.holds_function(self.operand_ty(arg)?) {
                self.function_value_at_slot(arg, self.operand_ty(arg)?)?
                    .delimited()
                    .to_owned()
            } else {
                self.operand_expr(arg)?.delimited().to_owned()
            });
        }
        // A mapping is asked for a key, and compares its values only with another.
        let compares_items = method == PyCollectionMethod::Equals
            || matches!(class, StdlibClass::PyDeque | StdlibClass::PyTuple);
        if method.compares_values()
            && compares_items
            && let Some(item) = self.compared_collection_item(receiver_ty)
            && let [other] = args
            && let Some(text) = self.comparison_by_test(method, item, (&receiver_text, other))?
        {
            return Ok((text, source_ty));
        }
        // The type argument of a key writes the text of a `KeyError`.
        let names_key = method.names_missing_key()
            && items
                .first()
                .is_some_and(|key| self.text_needs_type_argument(*key));
        let prefix = if names_key { "typed_" } else { "" };
        // `len` of a view is the machine length the steps of a loop compare.
        let name = match (class, method) {
            (StdlibClass::PyDictView, PyCollectionMethod::Len) => "count",
            _ => method.rust_name(),
        };
        Ok((
            receiver_text.postfix(format!(".{prefix}{name}({})", rendered.join(", "))),
            source_ty,
        ))
    }

    /// The type of what two containers of this class compare beside their keys:
    /// the items of a sequence, the values of a mapping.
    pub(super) fn compared_collection_item(&self, ty: TypeId) -> Option<TypeId> {
        let (class, args) = self.py_collection_class(ty).ok()?;
        if matches!(class, StdlibClass::PyDeque | StdlibClass::PyTuple) {
            return args.first().copied();
        }
        let is_mapping = matches!(
            class,
            StdlibClass::PyDefaultDict | StdlibClass::PyOrderedDict
        );
        args.get(1).copied().filter(|_| is_mapping)
    }

    /// `receiver.method(other)`, a method that compares items of type `item`,
    /// where Rust has no `==` for two of them.
    fn comparison_by_test(
        &self,
        method: PyCollectionMethod,
        item: TypeId,
        (receiver, other): (&RustExpr, &Operand),
    ) -> Result<Option<RustExpr>, EmitError> {
        let (left, right) = (RustExpr::path("smelt_item"), RustExpr::path("smelt_other"));
        let Some(test) = self.item_test(item, &left, &right)? else {
            return Ok(None);
        };
        let compared = self.operand_borrow_expr(other)?.looked_at();
        let (with, name) = (compared.delimited(), method.rust_name());
        Ok(Some(if method == PyCollectionMethod::Equals {
            receiver.postfix(format!(
                ".{name}_by({with}, |smelt_item, smelt_other| {test})"
            ))
        } else {
            RustExpr::atom(format!(
                "{{ let smelt_other = {with}; {}.{name}_by(|smelt_item| {test}) }}",
                receiver.tight()
            ))
        }))
    }

    /// An optional machine-integer operand (a deque bound, a `most_common`
    /// count) as the runtime's `Option<i64>`: `None` for the `None` literal
    /// the frontend passes when the source gives none.
    fn py_collection_optional_int(&self, arg: &Operand) -> Result<String, EmitError> {
        Ok(match self.mir.types.get(self.operand_ty(arg)?) {
            Some(Type::None(_)) => "None".to_owned(),
            Some(Type::Optional(..)) => self.operand_expr(arg)?.delimited().to_owned(),
            _ => format!("Some({})", self.operand_expr(arg)?.delimited()),
        })
    }

    /// The type a container method answers, from the receiver's class and
    /// type arguments (the same table the frontend types the call by).
    fn py_collection_result_ty(
        &self,
        method: PyCollectionMethod,
        receiver_ty: TypeId,
    ) -> Result<TypeId, EmitError> {
        let (class, args) = self.py_collection_class(receiver_ty)?;
        let py_int = self.type_id(Type::PyInt)?;
        let first = match args.first() {
            Some(first) => *first,
            None if matches!(class, StdlibClass::PyRange | StdlibClass::PyRangeObject) => py_int,
            None => {
                return Err(EmitError::new(
                    "internal: a Python collection type has no type argument",
                ));
            }
        };
        // The mapped value: a `Counter`'s is its `int` count.
        let value = if class == StdlibClass::PyCounter {
            py_int
        } else {
            args.get(1).copied().unwrap_or(first)
        };
        Ok(match method {
            PyCollectionMethod::Append
            | PyCollectionMethod::AppendLeft
            | PyCollectionMethod::Extend
            | PyCollectionMethod::ExtendLeft
            | PyCollectionMethod::Rotate
            | PyCollectionMethod::Clear
            | PyCollectionMethod::SetIndex
            | PyCollectionMethod::DeleteIndex
            | PyCollectionMethod::Remove
            | PyCollectionMethod::Reverse
            | PyCollectionMethod::Set
            | PyCollectionMethod::CounterDelete
            | PyCollectionMethod::MappingDelete
            | PyCollectionMethod::SetEntries
            | PyCollectionMethod::Update
            | PyCollectionMethod::UpdateCounts
            | PyCollectionMethod::Subtract
            | PyCollectionMethod::SubtractCounts
            | PyCollectionMethod::MoveToEnd => self.type_id(Type::UNDEFINED)?,
            PyCollectionMethod::DequePop
            | PyCollectionMethod::PopLeft
            | PyCollectionMethod::GetIndex
            | PyCollectionMethod::RangeNext => first,
            PyCollectionMethod::Len | PyCollectionMethod::RangeLen => self.type_id(Type::Int)?,
            PyCollectionMethod::Contains
            | PyCollectionMethod::Equals
            | PyCollectionMethod::RangeHasNext => self.type_id(Type::Bool)?,
            PyCollectionMethod::Count
            | PyCollectionMethod::Index
            | PyCollectionMethod::RangeStart
            | PyCollectionMethod::RangeStop
            | PyCollectionMethod::RangeStep
            | PyCollectionMethod::Total => py_int,
            PyCollectionMethod::Copy
            | PyCollectionMethod::Plus
            | PyCollectionMethod::Minus
            | PyCollectionMethod::Slice
            | PyCollectionMethod::Reversed => receiver_ty,
            PyCollectionMethod::RangeWalk => self.type_id(Type::Class {
                name: self
                    .mir
                    .symbols
                    .lookup_rendered(
                        smelt_stdlib::PY_RANGE_CLASS_NAME,
                        smelt_stdlib::PY_RANGE_CLASS_NAME,
                    )
                    .ok_or_else(|| EmitError::new("internal: the walk of a range has no class"))?,
                args: Vec::new(),
            })?,
            PyCollectionMethod::MaxLen => {
                self.type_id(Type::Optional(py_int, smelt_hir::Absence::Undefined))?
            }
            PyCollectionMethod::Items
                if matches!(
                    class,
                    StdlibClass::PyDeque
                        | StdlibClass::PyTuple
                        | StdlibClass::PyDictView
                        | StdlibClass::PyRangeObject
                ) =>
            {
                self.type_id(Type::List(first))?
            }
            PyCollectionMethod::Items if class == StdlibClass::PyFrozenSet => first,
            PyCollectionMethod::Items | PyCollectionMethod::MostCommon => {
                let pair = self.type_id(Type::Tuple(vec![first, value]))?;
                self.type_id(Type::List(pair))?
            }
            PyCollectionMethod::Keys | PyCollectionMethod::Elements => {
                self.type_id(Type::List(first))?
            }
            PyCollectionMethod::Values => self.type_id(Type::List(value))?,
            PyCollectionMethod::Get if class == StdlibClass::PyCounter => py_int,
            PyCollectionMethod::Get => {
                self.type_id(Type::Optional(value, smelt_hir::Absence::Undefined))?
            }
            PyCollectionMethod::GetOr
            | PyCollectionMethod::MappingPop
            | PyCollectionMethod::PopOr
            | PyCollectionMethod::SetDefault
            | PyCollectionMethod::GetOrInsert
            | PyCollectionMethod::GetItem => value,
            PyCollectionMethod::PopItem => self.type_id(Type::Tuple(vec![first, value]))?,
        })
    }
}
