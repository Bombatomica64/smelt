// The builtin `hash()`, and how an instance of a class hashes.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Equal values hash the same, numbers of different types included, and an
// `int`, a `float` and a tuple of them hash to the number `CPython` answers. A
// `str` hashes to another number in every run there, so to any here.

/// How the instances of a class hash.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HashRule {
    /// By a `__hash__` the program writes.
    Written,
    /// By the fields a frozen dataclass compares.
    Fields,
    /// Not at all: the class says what `==` is and not how to hash.
    Unhashable,
    /// By which object it is.
    Identity,
}

/// How a class says itself that its instances hash.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OwnHash {
    /// By the `__hash__` it writes.
    Written,
    /// By the one `@dataclass` generates.
    Generated,
    /// Not at all: `__hash__ = None`, or an `__eq__` alone.
    Unhashable,
    /// By which object it is: `__hash__ = object.__hash__`.
    Identity,
    /// As another class: `__hash__ = Base.__hash__`.
    Of {
        /// The name the module calls it by.
        written: String,
        /// The name its own module gives it.
        class: String,
    },
}

impl OwnHash {
    /// What `class` says, whose methods `generated` `@dataclass` writes.
    fn of(class: &StmtClassDef, generated: &GeneratedMethods) -> Option<Self> {
        let bound = class.body.iter().rev().find_map(|statement| match statement {
            Stmt::FunctionDef(function) => (function.name.as_str() == "__hash__").then_some(Self::Written),
            other => assigned_hash(other).and_then(Self::assigned),
        });
        // `NamedTuple` makes the class before it gives it the methods, so there
        // an `__eq__` leaves the hash of the tuple.
        let is_named_tuple = class.bases().iter().any(|base| last_name(base) == Some("NamedTuple"));
        let writes_equality = || !is_named_tuple && class.body.iter().any(|statement| matches!(statement, Stmt::FunctionDef(function) if function.name.as_str() == "__eq__"));
        bound
            .or_else(|| generated.hash.then_some(Self::Generated))
            .or_else(|| (generated.equality || writes_equality()).then_some(Self::Unhashable))
    }

    /// What `__hash__ = value` says.
    fn assigned(value: &Expr) -> Option<Self> {
        match value {
            Expr::NoneLiteral(_) => Some(Self::Unhashable),
            Expr::Attribute(attribute) if attribute.attr.as_str() == "__hash__" => match attribute.value.as_ref() {
                Expr::Name(owner) if owner.id.as_str() == "object" => Some(Self::Identity),
                Expr::Name(owner) => Some(Self::Of { written: owner.id.to_string(), class: owner.id.to_string() }),
                _ => None,
            },
            _ => None,
        }
    }
}

/// How an instance of a class of the program hashes by the `__hash__` of
/// `name`, which is no such class; `None` for a class that is unknown.
fn builtin_hash_rule(name: &str) -> Option<HashRule> {
    match name {
        // Each takes its own instances only, and raises for any other.
        "int" | "str" | "float" | "bool" | "complex" | "bytes" | "tuple" | "frozenset" | "range" => Some(HashRule::Written),
        "list" | "dict" | "set" | "bytearray" => Some(HashRule::Unhashable),
        exception => builtin_exception_chain(exception).map(|_| HashRule::Identity),
    }
}

/// The value `statement`, one of a class body, gives `__hash__`.
fn assigned_hash(statement: &Stmt) -> Option<&Expr> {
    let is_hash = |target: &Expr| expr_simple_name(target) == Some("__hash__");
    match statement {
        Stmt::Assign(assign) if matches!(assign.targets.as_slice(), [target] if is_hash(target)) => Some(&assign.value),
        Stmt::AnnAssign(assign) if is_hash(&assign.target) => assign.value.as_deref(),
        _ => None,
    }
}

/// `hash(None)`.
const NONE_HASH: i64 = 0xFCA8_6420;

impl ProgramClasses {
    /// How an instance of exactly the class named `class` hashes: as the first
    /// class of its method resolution order that has a say.
    fn hash_rule(&self, class: &str) -> HashRule {
        let hierarchy = self.hierarchy();
        let said = hierarchy.mro(class).iter().find_map(|name| {
            let own = self.sketches.get(name)?.hash.as_ref()?;
            Some(match own {
                OwnHash::Written => HashRule::Written,
                OwnHash::Generated if self.compared_names(name) == self.hashed_names(name) => HashRule::Fields,
                OwnHash::Generated => HashRule::Written,
                OwnHash::Unhashable => HashRule::Unhashable,
                OwnHash::Identity => HashRule::Identity,
                OwnHash::Of { class: other, .. } if self.sketches.contains_key(other) => match self.hash_rule(other) {
                    HashRule::Fields => HashRule::Written,
                    same => same,
                },
                // A class that is unknown is refused where it is lowered.
                OwnHash::Of { class: other, .. } => builtin_hash_rule(other).unwrap_or(HashRule::Unhashable),
            })
        });
        said.unwrap_or(HashRule::Identity)
    }

    /// The `__hash__` to write in the class named `class`, for one that hashes
    /// as another class, or by fields it does not all compare.
    fn hash_source(&self, class: &str) -> Option<String> {
        let by_fields = |owner: &str| {
            let fields = self.hashed_names(owner).iter().map(|name| format!("self.{name}, ")).collect::<Vec<_>>().concat();
            format!("def __hash__(self) -> int:\n    return hash(({fields}))\n")
        };
        match self.sketches.get(class)?.hash.as_ref()? {
            OwnHash::Generated if self.hash_rule(class) == HashRule::Written => Some(by_fields(class)),
            OwnHash::Of { class: other, .. } if !self.sketches.contains_key(other) => (builtin_hash_rule(other) == Some(HashRule::Written)).then(|| {
                format!("def __hash__(self) -> int:\n    raise TypeError(f\"descriptor '__hash__' requires a '{other}' object but received a '{{type(self).__name__}}'\")\n")
            }),
            OwnHash::Of { written, class: other } => match self.hash_rule(other) {
                HashRule::Fields => Some(by_fields(other)),
                HashRule::Written => Some(format!("def __hash__(self) -> int:\n    return {written}.__hash__(self)\n")),
                HashRule::Unhashable | HashRule::Identity => None,
            },
            _ => None,
        }
    }
}

impl ModuleBuilder<'_> {
    /// `class` with its `__hash__` as a method, or `None` when it has the one it
    /// hashes by, or none.
    fn with_hash_method(&self, class: &StmtClassDef, class_name: &str) -> Result<Option<StmtClassDef>, SmeltError> {
        if let Some(OwnHash::Of { written, class: owner }) = self.program_classes.sketches.get(class_name).and_then(|sketch| sketch.hash.as_ref())
            && !self.program_classes.sketches.contains_key(owner)
            && builtin_hash_rule(owner).is_none()
        {
            return Err(SmeltError::unsupported(self.span(class.name.range), format!("'__hash__ = {written}.__hash__': '{written}' is no class of the program")));
        }
        let source = self.program_classes.hash_source(class_name);
        let is_assigned = |statement: &Stmt| assigned_hash(statement).is_some_and(|value| OwnHash::assigned(value).is_some());
        if source.is_none() && !class.body.iter().any(is_assigned) {
            return Ok(None);
        }
        let mut extended = class.clone();
        extended.body.retain(|statement| !is_assigned(statement));
        if let Some(text) = source {
            let mut method = self.synthesized_stmt(&text, class.name.range)?;
            if let Stmt::FunctionDef(function) = &mut method {
                function.range = TextRange::empty(class.name.range.start());
            }
            extended.body.push(method);
        }
        Ok(Some(extended))
    }

    /// `hash(value)`.
    fn python_hash(&mut self, given: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        // A member of an `IntEnum` is its number, unless its class says how it hashes.
        let held = if self.is_hashed_by_class(Self::expr_ty(body, given)) { given } else { self.member_value(given, body) };
        let value = self.whole_tuple(held, body);
        let ty = Self::expr_ty(body, value);
        let int = self.intern_type(Type::PyInt);
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::PyInt | Type::Bool) => {
                let number = self.number_beside(value, int, body);
                Ok(self.py_numeric_call(PyNumericOp::HashInt, vec![number], span, body))
            }
            Some(Type::None(_)) => Ok(self.none_hash(span, body)),
            Some(Type::Float) => Ok(self.py_numeric_call(PyNumericOp::HashFloat, vec![value], span, body)),
            Some(Type::PyStr) => Ok(self.py_numeric_call(PyNumericOp::HashText, vec![value], span, body)),
            // A tuple of it holds another: written out, its hash would have no end.
            Some(Type::Union(arms)) if arms.iter().any(|arm| self.ctx.krate.types.arm_holds_union(ty, *arm)) => self.dynamic_hash(value, span, body),
            Some(Type::Union(_)) => self.union_member_dispatch(value, span, body, |this, member, inner| this.python_hash(member, span, inner)),
            Some(Type::Optional(inner, _)) => {
                let block = body.push_block(span);
                let local = self.bind_temporary(value, span, body, block);
                let present = self.narrowed_local_read(local, inner, span, body);
                let else_expr = self.python_hash(present, span, body)?;
                let (tested, none_ty) = (body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span }), self.intern_type(Type::UNDEFINED));
                let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
                let cond = self.compare_pair(CmpOp::Is, tested, none, span, body)?;
                let then_expr = self.none_hash(span, body);
                let chosen = body.push_expr(HirExpr { kind: ExprKind::Conditional { cond, then_expr, else_expr }, ty: int, span });
                Self::block_result(Some(block), chosen, body)
            }
            Some(Type::Tuple(items)) => {
                let block = body.push_block(span);
                let local = self.bind_temporary(value, span, body, block);
                let mut hashes = Vec::with_capacity(items.len());
                for (index, item_ty) in items.into_iter().enumerate() {
                    let tuple = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
                    let item = body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple, index }, ty: item_ty, span });
                    hashes.push(self.python_hash(item, span, body)?);
                }
                let all = self.py_numeric_call(PyNumericOp::HashTuple, hashes, span, body);
                Self::block_result(Some(block), all, body)
            }
            Some(Type::Class { .. }) if self.is_immutable_container(ty) || self.is_range(ty) => self.dynamic_hash(value, span, body),
            Some(Type::Class { name, .. }) => self.instance_hash(value, name, span, body),
            _ => self.dynamic_hash(value, span, body),
        }
    }

    /// Whether `ty` holds members of an `IntEnum` or a `StrEnum` whose class says
    /// how they hash.
    fn is_hashed_by_class(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.is_hashed_by_class(*arm)),
            Some(Type::Class { name, .. }) => {
                let class = self.ctx.krate.symbols.get(*name).unwrap_or_default();
                self.enum_data(ty).is_some() && self.program_classes.hash_rule(class) != HashRule::Identity
            }
            _ => false,
        }
    }

    /// `hash(value)` of a value only running tells how to hash, or that it
    /// cannot be.
    fn dynamic_hash(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        self.special_methods_ran(&[value], LOOKUP_METHODS, body);
        let dynamic = self.intern_type(Type::PyValue);
        let held = self.at_dynamic_slot(value, dynamic, body)?;
        Ok(self.py_numeric_call(PyNumericOp::HashValue, vec![held], span, body))
    }

    /// `hash(None)`.
    fn none_hash(&mut self, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let ty = self.intern_type(Type::PyInt);
        body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(NONE_HASH)), ty, span })
    }

    /// `hash(value)` of an instance of `class`.
    fn instance_hash(&mut self, value: smelt_hir::ExprId, class: Symbol, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let name = self.ctx.krate.symbols.get(class).unwrap_or_default().to_owned();
        let named_fields = self.named_tuple_fields.get(&name).cloned();
        let program = std::rc::Rc::clone(&self.program_classes);
        let rule = program.hash_rule(&name);
        let has_one_rule = program.hierarchy().below(&name).iter().all(|below| program.hash_rule(below) == rule);
        let fields = match (named_fields, rule) {
            (Some(fields), HashRule::Identity) if has_one_rule => fields,
            (_, HashRule::Written) if has_one_rule => {
                let call = ProtocolMethodCall { receiver: value, method: "__hash__".to_owned(), args: Vec::new() };
                let number = self.protocol_method_expr(call, body)?;
                return self.python_hash(number, span, body);
            }
            (_, HashRule::Fields) if program.hierarchy().below(&name).is_empty() => program.compared_names(&name),
            _ => return self.dynamic_hash(value, span, body),
        };
        let ty = Self::expr_ty(body, value);
        let block = body.push_block(span);
        let local = self.bind_temporary(value, span, body, block);
        let mut hashes = Vec::with_capacity(fields.len());
        for field in fields {
            let receiver = body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span });
            let field_name = self.intern_name(&field);
            let item = self.attribute_read(receiver, field_name, span, body)?;
            hashes.push(self.python_hash(item, span, body)?);
        }
        let all = self.py_numeric_call(PyNumericOp::HashTuple, hashes, span, body);
        Self::block_result(Some(block), all, body)
    }

    /// How the class named `class_name` hashes as a key, where that is not by
    /// the fields it compares or by which object it is.
    fn hash_protocol(&self, class_name: &str, class_ty: TypeId) -> Option<ClassProtocol> {
        match self.program_classes.hash_rule(class_name) {
            HashRule::Written => self.class_method_dispatch(class_ty, "__hash__").map(|found| ClassProtocol::Hash { method: Some(found.item) }),
            HashRule::Unhashable => Some(ClassProtocol::Hash { method: None }),
            HashRule::Fields | HashRule::Identity => None,
        }
    }
}
