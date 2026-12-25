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

/// `hash(None)`.
const NONE_HASH: i64 = 0xFCA8_6420;

impl ProgramClasses {
    /// How an instance of exactly the class named `class` hashes: as the first
    /// class of its method resolution order that has a say.
    fn hash_rule(&self, class: &str) -> HashRule {
        let hierarchy = self.hierarchy();
        let said = hierarchy.mro(class).iter().filter_map(|name| self.sketches.get(name)).find_map(|sketch| {
            if sketch.has_function("__hash__") {
                Some(HashRule::Written)
            } else if sketch.generated.hash {
                Some(HashRule::Fields)
            } else {
                (sketch.generated.equality || sketch.has_function("__eq__")).then_some(HashRule::Unhashable)
            }
        });
        said.unwrap_or(HashRule::Identity)
    }
}

impl ModuleBuilder<'_> {
    /// `hash(value)`.
    fn python_hash(&mut self, value: smelt_hir::ExprId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = Self::expr_ty(body, value);
        let int = self.intern_type(Type::PyInt);
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::PyInt | Type::Bool) => {
                let number = self.number_beside(value, int, body);
                Ok(self.py_numeric_call(PyNumericOp::HashInt, vec![number], span, body))
            }
            Some(Type::Float) => Ok(self.py_numeric_call(PyNumericOp::HashFloat, vec![value], span, body)),
            Some(Type::PyStr) => Ok(self.py_numeric_call(PyNumericOp::HashText, vec![value], span, body)),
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
            Some(Type::Class { name, .. }) => self.instance_hash(value, name, span, body),
            _ => Err(SmeltError::unsupported(span, "hash() of a value of this type is not supported")),
        }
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
            (Some(fields), _) => fields,
            (None, HashRule::Written) if has_one_rule => {
                let call = ProtocolMethodCall { receiver: value, method: "__hash__".to_owned(), args: Vec::new() };
                let number = self.protocol_method_expr(call, body)?;
                return self.python_hash(number, span, body);
            }
            (None, HashRule::Fields) if program.hierarchy().below(&name).is_empty() => program.compared_names(&name),
            _ => return Err(SmeltError::unsupported(span, format!("hash() of a {} is not supported", bare_class_name(&name)))),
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
