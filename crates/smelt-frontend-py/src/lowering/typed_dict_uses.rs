// What a program does with the dictionaries of a `TypedDict`, which are the
// structs `typed_dicts.rs` writes. Included into lowering.rs via include!, so
// this file uses plain comments.
//
// - `d["k"]` of a key every one has is a field, and everything known of an
//   attribute (what a test proved of it, `+=`) is known of it. One that may be
//   missing is read by the method that raises `KeyError`.
// - A key only running tells asks the method that compares it with each.
// - A display in a slot of the class is a construction, its values in the order
//   written.
// - What reads the whole dictionary at once (`items()`, `|`) reads a plain copy,
//   `as_dict()`. A slot that keeps it, one of no static type or of a `Mapping`,
//   holds the dictionary itself (`ClassProtocol::PyTypedDict`).

/// Where a dictionary made of others takes the value of one key, as source.
#[derive(Debug, Clone, Default)]
struct JoinedEntry {
    /// The value. `None` when no part has the key.
    value: Option<String>,
    /// The test of whether the key is there. `None` when it always is.
    has: Option<String>,
}

/// One part of a display, with what holds its value.
enum DisplayPart {
    /// `"k": v`, the key and the local of the value.
    Entry(String, String),
    /// `**d`, the local of the dictionary and its class.
    Spread(String, String),
}

/// `receiver.name` at `range`.
fn attribute_expr(receiver: &Expr, name: &str, range: TextRange) -> Expr {
    Expr::Attribute(ruff_python_ast::ExprAttribute {
        node_index: ruff_python_ast::AtomicNodeIndex::default(),
        range,
        value: Box::new(receiver.clone()),
        attr: ruff_python_ast::Identifier::new(name, range),
        ctx: ruff_python_ast::ExprContext::Load,
    })
}

/// `name=value` at `range`.
fn keyword_argument(name: &str, value: Expr, range: TextRange) -> ruff_python_ast::Keyword {
    ruff_python_ast::Keyword { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, arg: Some(ruff_python_ast::Identifier::new(name, range)), value }
}

/// The text of `key`, a string literal.
fn literal_key(key: &Expr) -> Option<&str> {
    if let Expr::StringLiteral(text) = key { Some(text.value.to_str()) } else { None }
}

impl ModuleBuilder<'_> {
    /// `module` with its `TypedDict`s written as the classes they are, and the
    /// types of the keys that classes of other modules give them.
    fn with_typed_dicts_written(&mut self, module: &ModModule) -> Option<ModModule> {
        // A module lowered by itself is the whole program.
        let is_whole = self.program_classes.sketches.is_empty() && self.program_classes.module_names.is_empty();
        self.typed_dicts = if is_whole {
            let mut read = TypedDicts::read(std::iter::once(module));
            read.read_displays(module, &self.resolved_types);
            std::rc::Rc::new(read)
        } else {
            std::rc::Rc::clone(&self.program_classes.typed_dicts)
        };
        let known = std::rc::Rc::clone(&self.typed_dicts);
        for entry in known.classes.values().flat_map(|class| &class.entries) {
            let Some(owner) = self.ctx.krate.symbols.lookup_rendered(&entry.owner, &entry.owner) else {
                continue;
            };
            let field = self.intern_name(&entry.field);
            let Some(stored) = self.field_type_on_class(owner, field) else {
                continue;
            };
            let ty = match self.ctx.krate.types.get(stored) {
                Some(&Type::Optional(present, _)) if !entry.is_required && entry.flag.is_none() => present,
                _ => stored,
            };
            self.type_aliases.insert(foreign_entry_type(&entry.owner, &entry.field), TypeAliasDef::of(ty));
        }
        known.written(module)
    }

    /// That the class `class`, written `name`, is a `TypedDict`: a slot of no static
    /// type holds its dictionaries as `dict`s.
    fn typed_dict_protocol(&self, class: Symbol, name: &str) -> Option<ClassProtocol> {
        let known = self.ctx.krate.symbols.get(class)?;
        self.typed_dicts.classes.get(known)?;
        let method = |table: &HashMap<String, HashMap<String, ItemId>>, called: &str| table.get(name)?.get(called).copied();
        Some(ClassProtocol::PyTypedDict {
            as_dict: method(&self.class_methods, "as_dict")?,
            dynamic: method(&self.class_methods, "take_entries").and_then(|take_entries| {
                Some(TypedDictMethods { take_entries, count: method(&self.class_methods, "__len__")?, key_at: method(&self.class_methods, "key_at")?, item_at: method(&self.class_methods, "item_at")? })
            }),
        })
    }

    /// The `TypedDict` whose dictionaries the type `ty` is of, by name.
    fn typed_dict_at(&self, ty: TypeId) -> Option<&str> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        let class = self.ctx.krate.symbols.get(name)?;
        self.typed_dicts.classes.get_key_value(class).map(|(known, _)| known.as_str())
    }

    /// The `TypedDict`s whose dictionaries the type `ty`, one or a union of several, is
    /// of. Empty when it has a value that is none.
    fn typed_dicts_at(&self, ty: TypeId) -> Vec<String> {
        let members = if let Some(Type::Union(several)) = self.ctx.krate.types.get(ty) { several.as_slice() } else { std::slice::from_ref(&ty) };
        members.iter().map(|&member| self.typed_dict_at(member).map(str::to_owned)).collect::<Option<Vec<_>>>().unwrap_or_default()
    }

    /// Whether `ty` is a `TypedDict` that declares none of the keys `names`.
    fn has_no_key_of(&self, ty: TypeId, names: &[String]) -> bool {
        self.typed_dict_at(ty).and_then(|class| self.typed_dicts.classes.get(class)).is_some_and(|class| names.iter().all(|name| class.entry(name).is_none()))
    }

    /// Whether a value of type `ty` is, or holds, a dictionary of a `TypedDict`.
    fn holds_typed_dict(&self, ty: TypeId) -> bool {
        self.ctx.krate.types.search(ty, |part, kind| match kind {
            _ if self.typed_dict_at(part).is_some() => Step::Found,
            Type::Optional(..) | Type::Union(_) | Type::List(_) | Type::Set(_) | Type::Tuple(_) | Type::Dict(..) => Step::Into,
            _ => Step::Past,
        })
    }

    /// The `TypedDict`s that `receiver` is a dictionary of one of, where its type is
    /// known without lowering it.
    fn known_typed_dicts(&mut self, receiver: &Expr, body: &Body) -> Vec<String> {
        if self.typed_dicts.classes.is_empty() {
            return Vec::new();
        }
        let ty = self.held_union(receiver).or_else(|| self.static_receiver_type(receiver, body));
        ty.map_or_default(|known| self.typed_dicts_at(known))
    }

    /// The union of those members that the tests before it left `receiver`.
    fn held_union(&mut self, receiver: &Expr) -> Option<TypeId> {
        let key = self.narrowing_key(receiver)?;
        self.scope.narrowed.sure(key).filter(|&proved| matches!(self.ctx.krate.types.get(proved), Some(Type::Union(_))))
    }

    /// The `TypedDict` that `receiver` is a dictionary of.
    fn typed_dict_of(&mut self, receiver: &Expr, body: &mut Body) -> Option<String> {
        <[String; 1]>::try_from(self.typed_dicts_of(receiver, body)).ok().map(|[only]| only)
    }

    /// The `TypedDict`s that `receiver` is a dictionary of one of.
    fn typed_dicts_of(&mut self, receiver: &Expr, body: &mut Body) -> Vec<String> {
        if self.typed_dicts.classes.is_empty() {
            return Vec::new();
        }
        let known = self.held_union(receiver).or_else(|| self.static_receiver_type(receiver, body));
        let ty = known.or_else(|| {
            let read = GivenArgument { name: String::new(), annotation: receiver.clone(), declared: None, value: receiver.clone(), is_rest: false };
            self.argument_type(&read, body)
        });
        ty.map_or_default(|found| self.typed_dicts_at(found))
    }

    /// The entry of `key` in each of `classes`, as one: it is required where every one
    /// requires it.
    fn joint_entry(&self, classes: &[String], key: &str) -> Option<TypedDictEntry> {
        let entries = classes.iter().map(|class| self.typed_dict_entry(class, key)).collect::<Option<Vec<_>>>()?;
        let is_required = entries.iter().all(|entry| entry.is_required);
        let first = entries.first()?.clone();
        entries.iter().all(|entry| entry.field == first.field).then_some(TypedDictEntry { is_required, ..first })
    }

    /// The entry of `key` in the `TypedDict` called `class`.
    fn typed_dict_entry(&self, class: &str, key: &str) -> Option<TypedDictEntry> {
        self.typed_dicts.classes.get(class)?.entry(key).cloned()
    }

    /// The field that `expr` reads, `d["k"]` or `d.get("k")`, as an attribute: what
    /// a test proves of one holds of the other.
    fn typed_dict_place(&mut self, expr: &Expr, body: &Body) -> Option<Expr> {
        let (receiver, key) = match expr {
            Expr::Subscript(subscript) => (subscript.value.as_ref(), subscript.slice.as_ref()),
            Expr::Call(call) => match (call.func.as_ref(), call.arguments.args.as_ref(), call.arguments.keywords.as_ref()) {
                (Expr::Attribute(method), [key], []) if method.attr.as_str() == "get" => (method.value.as_ref(), key),
                _ => return None,
            },
            _ => return None,
        };
        let text = literal_key(key)?;
        let classes = self.known_typed_dicts(receiver, body);
        let entry = self.joint_entry(&classes, text)?;
        Some(attribute_expr(receiver, &entry.field, expr.range()))
    }

    /// The type of `d["k"]` of a key that may be missing: the read raises where it is, so
    /// it is that of the value. `None` for any other expression.
    fn typed_dict_item_type(&mut self, item: &Expr, body: &Body) -> Option<TypeId> {
        let Expr::Subscript(subscript) = item else {
            return None;
        };
        let classes = self.known_typed_dicts(&subscript.value, body);
        let entry = self.joint_entry(&classes, literal_key(&subscript.slice)?)?;
        if entry.is_required || entry.flag.is_some() {
            return None;
        }
        let stored = self.static_held_type(&attribute_expr(&subscript.value, &entry.field, subscript.range), body)?;
        Some(if let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(stored) { present } else { stored })
    }

    /// `d["k"]`, or `d[key]`.
    fn typed_dict_read(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let classes = self.typed_dicts_of(&sub.value, body);
        let Some(class) = classes.first() else {
            return Ok(None);
        };
        if literal_key(&sub.slice).is_none() && classes.len() == 1 {
            let method = format!("item_of_{}", class.replace('.', "_"));
            return self.expression(&method_call_expr(&sub.value, &method, vec![Expr::clone(&sub.slice)], sub.range), body).map(Some);
        }
        let Some(entry) = literal_key(&sub.slice).and_then(|text| self.joint_entry(&classes, text)) else {
            let plain = method_call_expr(&sub.value, "as_dict", Vec::new(), sub.range);
            let mut read = sub.clone();
            *read.value = plain;
            return self.expression(&Expr::Subscript(read), body).map(Some);
        };
        let place = attribute_expr(&sub.value, &entry.field, sub.range);
        let read = if entry.is_required || self.is_narrowed(&place) { place } else { method_call_expr(&sub.value, &format!("get_{}", entry.field), Vec::new(), sub.range) };
        self.expression(&read, body).map(Some)
    }

    /// The method that stores in the item `sub`, with the arguments before the
    /// value. `Err` holds the field when it is one.
    fn typed_dict_store(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Option<Result<(String, Vec<Expr>), Expr>> {
        let classes = self.typed_dicts_of(&sub.value, body);
        let class = classes.first()?;
        Some(match literal_key(&sub.slice).and_then(|key| self.joint_entry(&classes, key)) {
            Some(entry) if entry.is_required => Err(attribute_expr(&sub.value, &entry.field, sub.range)),
            Some(entry) => Ok((format!("set_{}", entry.field), Vec::new())),
            None => Ok((format!("set_item_of_{}", class.replace('.', "_")), vec![Expr::clone(&sub.slice)])),
        })
    }

    /// `del d["k"]`, as the call of a method.
    fn typed_dict_delete(&mut self, sub: &ruff_python_ast::ExprSubscript, body: &mut Body) -> Result<Option<Expr>, SmeltError> {
        let classes = self.typed_dicts_of(&sub.value, body);
        let Some(class) = classes.first() else {
            return Ok(None);
        };
        let Some(text) = literal_key(&sub.slice) else {
            let method = format!("remove_item_of_{}", class.replace('.', "_"));
            return Ok(Some(method_call_expr(&sub.value, &method, vec![Expr::clone(&sub.slice)], sub.range)));
        };
        match self.joint_entry(&classes, text) {
            Some(entry) if !entry.is_required => Ok(Some(method_call_expr(&sub.value, &format!("remove_{}", entry.field), Vec::new(), sub.range))),
            _ => Err(SmeltError::unsupported(self.span(sub.range), format!("`del` of the key '{text}', which every `{class}` has"))),
        }
    }

    /// `"k" in d` of a key that may be missing, as the test of its field.
    fn typed_dict_contains(&mut self, compare: &ruff_python_ast::ExprCompare, body: &Body) -> Option<Expr> {
        let ([op @ (CmpOp::In | CmpOp::NotIn)], [searched]) = (&*compare.ops, compare.comparators()) else {
            return None;
        };
        let key = literal_key(compare.first_operand())?;
        let classes = self.known_typed_dicts(searched, body);
        let entry = self.joint_entry(&classes, key).filter(|entry| !entry.is_required)?;
        let Some(flag) = &entry.flag else {
            let mut test = compare.clone();
            test.ops = Box::new([if *op == CmpOp::In { CmpOp::IsNot } else { CmpOp::Is }]);
            test.operands = Box::new([attribute_expr(searched, &entry.field, compare.range), Expr::NoneLiteral(ruff_python_ast::ExprNoneLiteral { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: compare.range })]);
            return Some(Expr::Compare(test));
        };
        let found = attribute_expr(searched, flag, compare.range);
        Some(if *op == CmpOp::In {
            found
        } else {
            Expr::UnaryOp(ruff_python_ast::ExprUnaryOp { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: compare.range, op: ruff_python_ast::UnaryOp::Not, operand: Box::new(found) })
        })
    }

    /// What `d["kind"]` being one of `values` proves of `d`, one of several `TypedDict`s:
    /// that it is of those whose `kind` may be one, or, where it is none, of those where it
    /// may be another.
    fn literal_key_facts(&mut self, tested: &Expr, values: &[&Expr], body: &Body) -> Option<NarrowingFacts> {
        let Expr::Subscript(subscript) = tested else {
            return None;
        };
        let key = literal_key(&subscript.slice)?;
        if self.typed_dicts.classes.is_empty() || !values.iter().all(|value| value.is_literal_expr()) {
            return None;
        }
        let (place, base_ty) = self.tested_place(&subscript.value, body)?;
        let known_ty = self.scope.narrowed.get(place).unwrap_or(base_ty);
        let (mut may_be, mut may_differ) = (Vec::new(), Vec::new());
        for member in self.flattened_members(known_ty) {
            let literals = self.typed_dict_at(member).and_then(|class| self.typed_dicts.classes.get(class)?.entry(key)?.literals.as_deref());
            let is_given = |listed: &Expr| values.iter().any(|value| is_same_literal(listed, value));
            if literals.is_none_or(|listed| listed.iter().any(is_given)) {
                may_be.push(member);
            }
            if literals.is_none_or(|listed| !listed.iter().all(is_given)) {
                may_differ.push(member);
            }
        }
        let mut fact = |held: &[TypeId]| self.narrowed_member_type(base_ty, held).map(|ty| (place, Fact::sure(ty))).into_iter().collect();
        Some(NarrowingFacts { then_facts: fact(&may_be), else_facts: fact(&may_differ) })
    }

    /// What is known in each case of a `match d["kind"]`: that no earlier one matched, and
    /// what its own pattern proves.
    fn literal_case_facts(&mut self, match_stmt: &StmtMatch, body: &Body) -> Vec<Vec<(NarrowKey, Fact)>> {
        let mut unmatched: Vec<(NarrowKey, Fact)> = Vec::new();
        let mut found = Vec::new();
        for case in &match_stmt.cases {
            let values = pattern_literals(&case.pattern);
            let facts = self.with_narrowings(&unmatched, |this| this.literal_key_facts(&match_stmt.subject, &values, body)).filter(|_| !values.is_empty());
            let mut known = unmatched.clone();
            if let Some(proved) = facts {
                known.extend(proved.then_facts);
                if case.guard.is_none() {
                    unmatched.extend(proved.else_facts);
                }
            }
            found.push(known);
        }
        found
    }

    /// What `test`, a comparison of a key with a literal, proves of the dictionary.
    fn literal_key_comparison(&mut self, compare: &ruff_python_ast::ExprCompare, body: &Body) -> Option<NarrowingFacts> {
        let ([op @ (CmpOp::Eq | CmpOp::NotEq | CmpOp::Is | CmpOp::IsNot)], [right]) = (&*compare.ops, compare.comparators()) else {
            return None;
        };
        let left = compare.first_operand();
        let facts = self.literal_key_facts(left, &[right], body).or_else(|| self.literal_key_facts(right, &[left], body))?;
        Some(if matches!(op, CmpOp::Eq | CmpOp::Is) { facts } else { NarrowingFacts { then_facts: facts.else_facts, else_facts: facts.then_facts } })
    }

    /// `value`, a dictionary of a `TypedDict`, as a plain one with its entries. Any other
    /// value is returned as it is.
    fn plain_dict(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if self.typed_dicts_at(Self::expr_ty(body, value)).len() > 1 {
            let span = Self::expr_span(body, value);
            return self.union_member_dispatch(value, span, body, |this, member, inner| this.plain_dict(member, inner));
        }
        if self.typed_dict_at(Self::expr_ty(body, value)).is_none() {
            return Ok(value);
        }
        self.protocol_method_expr(ProtocolMethodCall { receiver: value, method: "as_dict".to_owned(), args: Vec::new() }, body)
    }

    /// `value` as a plain dictionary where it is one of several `TypedDict`s: each is
    /// iterated by a method of its own.
    fn one_of_typed_dicts(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        if self.typed_dicts_at(Self::expr_ty(body, value)).len() < 2 { value } else { self.plain_dict(value, body).unwrap_or(value) }
    }

    /// `value` at `slot`, one of a plain dictionary, when it is of a `TypedDict`: the
    /// same dictionary, which both names change.
    fn plain_dict_at(&mut self, value: smelt_hir::ExprId, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, slot);
        if !matches!(self.ctx.krate.types.get(present), Some(Type::Dict(..))) {
            return Ok(value);
        }
        if !self.typed_dicts.has_dynamic || self.typed_dicts_at(Self::expr_ty(body, value)).is_empty() {
            return self.plain_dict(value, body);
        }
        let (key, item) = (self.intern_type(Type::PyStr), self.intern_type(Type::PyValue));
        let target = self.intern_type(Type::Dict(key, item));
        let span = Self::expr_span(body, value);
        Ok(body.push_expr(HirExpr { kind: ExprKind::PyValueRead { value, target, can_fail: false }, ty: target, span }))
    }

    /// Two operands compared by `op`, where a dictionary of a `TypedDict` beside
    /// one of another type is compared by its entries.
    fn dicts_compared(&mut self, op: CmpOp, (left, right): (smelt_hir::ExprId, smelt_hir::ExprId), body: &mut Body) -> Result<(smelt_hir::ExprId, smelt_hir::ExprId), SmeltError> {
        let (left_ty, right_ty) = (Self::expr_ty(body, left), Self::expr_ty(body, right));
        let is_entries = |this: &Self, ty| !this.typed_dicts_at(ty).is_empty() || matches!(this.ctx.krate.types.get(ty), Some(Type::Dict(..)));
        if left_ty == right_ty || !matches!(op, CmpOp::Eq | CmpOp::NotEq) || !is_entries(self, left_ty) || !is_entries(self, right_ty) {
            return Ok((left, right));
        }
        Ok((self.plain_dict(left, body)?, self.plain_dict(right, body)?))
    }

    /// `d | other`, a new dictionary of the `TypedDict` of `d` where the other one's
    /// keys are its own.
    fn typed_dict_union(&mut self, union: &ruff_python_ast::ExprBinOp, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if union.op != Operator::BitOr {
            return Ok(None);
        }
        let Some(class) = self.typed_dict_of(&union.left, body) else {
            return Ok(None);
        };
        let has_own_keys = |display: &ruff_python_ast::ExprDict| display.items.iter().all(|item| item.key.as_ref().and_then(literal_key).is_some_and(|key| self.typed_dict_entry(&class, key).is_some()));
        let mut items = vec![ruff_python_ast::DictItem { key: None, value: Expr::clone(&union.left) }];
        match union.right.as_ref() {
            Expr::Dict(display) if has_own_keys(display) => items.extend(display.items.iter().cloned()),
            other if self.typed_dict_of(other, body).as_deref() == Some(&class) => items.push(ruff_python_ast::DictItem { key: None, value: other.clone() }),
            _ => return Ok(None),
        }
        let left = self.expression(&union.left, body)?;
        let slot = Self::expr_ty(body, left);
        let display = ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: union.range, items };
        self.typed_dict_made(&display, slot, body).map(Some)
    }

    /// `d |= other`, as `d.update(other)`. Whether it is one.
    fn typed_dict_in_place(&mut self, aug: &StmtAugAssign, body: &mut Body, block: smelt_hir::BlockId) -> Result<bool, SmeltError> {
        if aug.op != Operator::BitOr || self.typed_dict_of(&aug.target, body).is_none() {
            return Ok(false);
        }
        let mut updated = Expr::clone(&aug.target);
        if let Expr::Name(name) = &mut updated {
            name.ctx = ruff_python_ast::ExprContext::Load;
        }
        let call = self.expression(&method_call_expr(&updated, "update", vec![Expr::clone(&aug.value)], aug.range), body)?;
        body.push_stmt_to_block(block, HirStmt::Expr(call));
        Ok(true)
    }

    /// A method of a dictionary of a `TypedDict`, `dict(d)`, or the construction
    /// of one: `Row(id=1)`.
    fn typed_dict_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.typed_dicts.classes.is_empty() {
            return Ok(None);
        }
        if let Some(made) = self.typed_dict_construction(call, type_hint, body)? {
            return Ok(Some(made));
        }
        if let (Expr::Name(name), [given]) = (call.func.as_ref(), call.arguments.args.as_ref())
            && name.id.as_str() == "dict"
            && !self.program_binds_name("dict")
            && !self.typed_dicts_of(given, body).is_empty()
        {
            let mut plain = call.clone();
            plain.arguments.args = vec![method_call_expr(given, "as_dict", Vec::new(), given.range())].into();
            return self.call_expression_with_hint(&plain, body, type_hint).map(Some);
        }
        let Expr::Attribute(method) = call.func.as_ref() else {
            return Ok(None);
        };
        let name = method.attr.as_str();
        if !matches!(name, "get" | "pop" | "setdefault" | "update" | "items" | "keys" | "values" | "copy") {
            return Ok(None);
        }
        let classes = self.typed_dicts_of(&method.value, body);
        let Some(class) = classes.first() else {
            return Ok(None);
        };
        match name {
            "get" | "pop" | "setdefault" => self.typed_dict_lookup(call, method, &classes, body).map(Some),
            "update" => self.typed_dict_update(call, method, class, body).map(Some),
            "copy" => {
                let copied = self.expression(&method.value, body)?;
                let span = self.span(call.range());
                let copy = |this: &mut Self, member: smelt_hir::ExprId, inner: &mut Body| {
                    let own = this.typed_dict_at(Self::expr_ty(inner, member)).unwrap_or_default().replace('.', "_");
                    this.protocol_method_expr(ProtocolMethodCall { receiver: member, method: format!("copy_of_{own}"), args: Vec::new() }, inner)
                };
                if classes.len() == 1 { copy(self, copied, body).map(Some) } else { self.union_member_dispatch(copied, span, body, copy).map(Some) }
            }
            _ => {
                let mut viewed = call.clone();
                *viewed.func = attribute_expr(&method_call_expr(&method.value, "as_dict", Vec::new(), call.range()), name, call.range());
                self.call_expression_with_hint(&viewed, body, type_hint).map(Some)
            }
        }
    }

    /// `d.get(key, default)`, `d.pop(key, default)` and `d.setdefault(key, value)`.
    fn typed_dict_lookup(&mut self, call: &ruff_python_ast::ExprCall, method: &ruff_python_ast::ExprAttribute, classes: &[String], body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let (Some(key), []) = (call.arguments.args.first(), call.arguments.keywords.as_ref()) else {
            return Err(SmeltError::unsupported(span, format!("`{}()` of a `{}` takes a key and a value", method.attr, classes.join(" | "))));
        };
        let entry = literal_key(key).and_then(|text| self.joint_entry(classes, text));
        let is_get = method.attr.as_str() == "get";
        if let (true, Some(found), None) = (is_get, &entry, call.arguments.args.get(1)) {
            return self.expression(&attribute_expr(&method.value, &found.field, call.range()), body);
        }
        let block = body.push_block(span);
        let mut receiver = Expr::clone(&method.value);
        self.hold_argument(&mut receiver, block, body)?;
        let mut held_key = key.clone();
        self.hold_argument(&mut held_key, block, body)?;
        let slot = entry.as_ref().and_then(|found| self.typed_dict_value_type(&found.owner, found));
        let default = match call.arguments.args.get(1) {
            Some(given) => {
                let mut held = given.clone();
                let is_own = method.attr.as_str() == "setdefault" || is_empty_display(given) || matches!(given, Expr::Dict(_) | Expr::List(_));
                self.hold_typed(&mut held, slot.filter(|_| is_own), block, body)?;
                Some(held)
            }
            None => None,
        };
        let names = [("d", &receiver), ("k", &held_key), ("v", default.as_ref().unwrap_or(&held_key))];
        // The expression that answers, or nothing where the answer is held as `smelt_found`.
        let answer = match (method.attr.as_str(), default.is_some()) {
            ("get", true) => Some("d[k] if k in d else v"),
            ("get", false) => Some("d[k] if k in d else None"),
            ("pop", has_default) => {
                let (removal, first) = if has_default { ("if k in d:\n    del d[k]\n", "d[k] if k in d else v") } else { ("del d[k]", "d[k]") };
                self.typed_dict_statement(removal, &names, Some(first), body, block)?;
                None
            }
            _ => {
                self.typed_dict_statement("if k not in d:\n    d[k] = v\n", &names, None, body, block)?;
                Some("d[k]")
            }
        };
        let read = match answer {
            Some(source) => self.typed_dict_source(source, &names, call.range())?,
            None => name_expr("smelt_found", call.range()),
        };
        let value = self.expression(&read, body)?;
        Self::block_result(Some(block), value, body)
    }

    /// Run `source`, a statement that reads `names`, in `block`, after the value of
    /// `first` is held there as `smelt_found`.
    #[expect(clippy::too_many_arguments, reason = "a statement, what it reads, and where it goes")]
    fn typed_dict_statement(&mut self, source: &str, names: &[(&str, &Expr)], first: Option<&str>, body: &mut Body, block: smelt_hir::BlockId) -> Result<(), SmeltError> {
        let range = names.first().map_or_default(|(_, expr)| expr.range());
        if let Some(text) = first {
            let mut found = self.typed_dict_source(text, names, range)?;
            let (name, _) = self.hold_value(&mut found, block, body)?;
            if let Some(local) = self.scope.locals.get(&name).copied() {
                self.scope.locals.insert("smelt_found".to_owned(), local);
            }
        }
        for mut stmt in Self::template_statements(source, range, self.span(range))? {
            let replaced = NamedParts { parts: names };
            ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&replaced, &mut stmt);
            self.statement_in_block(&stmt, body, block)?;
        }
        Ok(())
    }

    /// The expression `source` with each of `names` in its place.
    fn typed_dict_source(&self, source: &str, names: &[(&str, &Expr)], range: TextRange) -> Result<Expr, SmeltError> {
        let mut read = synthesized_expression(source, range).ok_or_else(|| SmeltError::unsupported(self.span(range), "internal error: an expression of a `TypedDict` does not parse"))?;
        ruff_python_ast::visitor::transformer::Transformer::visit_expr(&NamedParts { parts: names }, &mut read);
        Ok(read)
    }

    /// The type of the value of `entry`.
    fn typed_dict_value_type(&mut self, class: &str, entry: &TypedDictEntry) -> Option<TypeId> {
        let owner = self.ctx.krate.symbols.lookup_rendered(class, class)?;
        let field = self.intern_name(&entry.field);
        let stored = self.field_type_on_class(owner, field)?;
        Some(match self.ctx.krate.types.get(stored) {
            Some(&Type::Optional(present, _)) if !entry.is_required && entry.flag.is_none() => present,
            _ => stored,
        })
    }

    /// `d.update(..)`: each value given, then each stored.
    fn typed_dict_update(&mut self, call: &ruff_python_ast::ExprCall, method: &ruff_python_ast::ExprAttribute, class: &str, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(call.range());
        let block = body.push_block(span);
        let mut receiver = Expr::clone(&method.value);
        self.hold_argument(&mut receiver, block, body)?;
        let mut items = Vec::new();
        for given in &call.arguments.args {
            match given {
                Expr::Dict(display) => items.extend(display.items.iter().cloned()),
                _ => items.push(ruff_python_ast::DictItem { key: None, value: given.clone() }),
            }
        }
        items.extend(call.arguments.keywords.iter().map(keyword_item));
        for item in &mut items {
            if let Some(key) = &mut item.key {
                self.hold_argument(key, block, body)?;
            }
            let entry = item.key.as_ref().and_then(literal_key).and_then(|key| self.typed_dict_entry(class, key));
            let slot = entry.and_then(|found| self.typed_dict_value_type(class, &found));
            self.hold_typed(&mut item.value, slot, block, body)?;
        }
        for item in &items {
            let key = item.key.as_ref().unwrap_or(&item.value);
            let names = [("d", &receiver), ("k", key), ("v", &item.value)];
            if item.key.is_some() {
                self.typed_dict_statement("d[k] = v", &names, None, body, block)?;
                continue;
            }
            let Some(other) = self.typed_dict_of(&item.value, body) else {
                let method_name = format!("set_item_of_{}", class.replace('.', "_"));
                let source = format!("for smelt_key, smelt_value in v.items():\n    d.{method_name}(smelt_key, smelt_value)\n");
                self.typed_dict_statement(&source, &names, None, body, block)?;
                continue;
            };
            let given = self.typed_dicts.classes.get(&other).cloned().unwrap_or_default();
            for entry in &given.entries {
                let key_text = python_text(&entry.key);
                let store = if entry.is_required { format!("d[{key_text}] = v[{key_text}]") } else { format!("if {key_text} in v:\n    d[{key_text}] = v[{key_text}]\n") };
                self.typed_dict_statement(&store, &names, None, body, block)?;
            }
        }
        let none = self.intern_type(Type::UNDEFINED);
        let answer = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none, span });
        Self::block_result(Some(block), answer, body)
    }

    /// `Row(id=1)`, `Row({"id": 1})` or `Row(other, id=1)`, as the display with the same
    /// entries.
    fn typed_dict_construction(&mut self, call: &ruff_python_ast::ExprCall, type_hint: Option<TypeId>, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let written = ruff_python_ast::helpers::map_subscript(&call.func);
        let name = match written {
            Expr::Name(name) if !self.scope.locals.contains_key(name.id.as_str()) => name.id.to_string(),
            Expr::Attribute(_) => match self.nested_class_path(written) {
                Some(path) => path,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        let class = match self.items.get(&name).map(|item| self.item_ref(*item)) {
            Some(Item::Class(class)) => class.name,
            _ => return Ok(None),
        };
        let is_known = self.ctx.krate.symbols.get(class).is_some_and(|known| self.typed_dicts.classes.contains_key(known));
        // The methods of the class construct it from its fields.
        if !is_known || call.arguments.keywords.iter().any(|keyword| keyword.arg.as_deref() == Some("smelt_order")) {
            return Ok(None);
        }
        let given = if call.func.is_subscript_expr() { Some(self.annotation_to_hir(&call.func)?) } else { type_hint.and_then(|slot| self.slot_of_class(slot, class)) };
        let slot = given.unwrap_or_else(|| self.intern_type(Type::Class { name: class, args: Vec::new() }));
        let mut items = Vec::new();
        for argument in &call.arguments.args {
            match argument {
                Expr::Dict(display) => items.extend(display.items.iter().cloned()),
                _ => items.push(ruff_python_ast::DictItem { key: None, value: argument.clone() }),
            }
        }
        items.extend(call.arguments.keywords.iter().map(keyword_item));
        let display = ruff_python_ast::ExprDict { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: call.range(), items };
        self.typed_dict_made(&display, slot, body).map(Some)
    }

    /// The type of the `TypedDict` that `display` makes a dictionary of in a slot
    /// of type `slot`: of several, the one whose keys and literal values it has.
    fn typed_dict_slot(&mut self, display: &ruff_python_ast::ExprDict, slot: Option<TypeId>) -> Option<TypeId> {
        if self.typed_dicts.classes.is_empty() {
            return None;
        }
        let members = self.flattened_members(slot?);
        let is_one = |this: &Self, ty: &TypeId| this.typed_dict_at(*ty).is_some_and(|class| this.fits_display(class, display));
        let mut fitting = members.iter().copied().filter(|ty| is_one(self, ty));
        if let Some(found) = fitting.next() {
            return Some(found);
        }
        let mut several = members.iter().copied().filter(|&ty| self.typed_dict_at(ty).is_some() || matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(..))));
        let only = several.next().filter(|_| several.next().is_none())?;
        self.typed_dict_at(only).map(|_| only)
    }

    /// Whether the entries of `display` are those of the `TypedDict` called `class`.
    fn fits_display(&self, class: &str, display: &ruff_python_ast::ExprDict) -> bool {
        let Some(known) = self.typed_dicts.classes.get(class) else {
            return false;
        };
        let has_spread = display.items.iter().any(|item| item.key.is_none());
        let keys = display.items.iter().filter_map(|item| item.key.as_ref().and_then(literal_key)).collect::<HashSet<_>>();
        let is_whole = has_spread || known.entries.iter().all(|entry| !entry.is_required || keys.contains(entry.key.as_str()));
        is_whole
            && display.items.iter().all(|item| item.key.as_ref().is_none_or(|key| literal_key(key).and_then(|text| known.entry(text)).is_some_and(|entry| !item.value.is_literal_expr() || entry.literals.as_ref().is_none_or(|listed| listed.iter().any(|value| is_same_literal(value, &item.value))))))
    }

    /// The dictionary of type `slot` that `display` makes.
    fn typed_dict_made(&mut self, display: &ruff_python_ast::ExprDict, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(display.range);
        let class = self.typed_dict_at(slot).map(str::to_owned).ok_or_else(|| SmeltError::unsupported(span, "internal error: a display of no `TypedDict`"))?;
        let known = self.typed_dicts.classes.get(&class).cloned().unwrap_or_default();
        let written = display.items.iter().map(|item| item.key.as_ref().and_then(literal_key)).collect::<Vec<_>>();
        let distinct = written.iter().flatten().collect::<HashSet<_>>().len() == written.len();
        if distinct && written.iter().flatten().all(|key| known.entry(key).is_some()) {
            return self.typed_dict_of_entries(display, (&known, slot), body);
        }
        let block = body.push_block(span);
        let mut parts = Vec::new();
        for item in &display.items {
            let mut value = item.value.clone();
            let Some(key) = item.key.as_ref() else {
                self.hold_typed(&mut value, None, block, body)?;
                let Some(spread) = self.typed_dict_of(&value, body) else {
                    return self.typed_dict_read_from(display, slot, body);
                };
                parts.push(DisplayPart::Spread(expr_text(&value), spread));
                continue;
            };
            let Some(entry) = literal_key(key).and_then(|text| known.entry(text)) else {
                return self.typed_dict_read_from(display, slot, body);
            };
            let entry_slot = self.typed_dict_value_type(&class, entry);
            self.hold_typed(&mut value, entry_slot, block, body)?;
            let held = if value.is_literal_expr() { self.hold_value(&mut value, block, body)?.0 } else { expr_text(&value) };
            parts.push(DisplayPart::Entry(entry.key.clone(), held));
        }
        let spreads = parts.iter().filter(|part| matches!(part, DisplayPart::Spread(..))).count();
        let has_other_keys = parts.iter().any(|part| matches!(part, DisplayPart::Spread(_, name) if self.typed_dicts.classes.get(name).is_none_or(|spread| spread.entries.iter().any(|entry| known.entry(&entry.key).is_none()))));
        // The keys no class declares are not known here.
        if has_other_keys || self.typed_dicts.has_dynamic && spreads > 1 {
            return self.typed_dict_read_from(display, slot, body);
        }
        let source = self.joined_source(&known, &parts);
        let made = synthesized_expression(&source, display.range).ok_or_else(|| SmeltError::unsupported(span, "internal error: a construction does not parse"))?;
        let Expr::Call(construction) = made else {
            return Err(SmeltError::unsupported(span, "internal error: a construction is no call"));
        };
        let symbol = self.typed_dict_symbol(slot, span)?;
        let value = self.construction(&construction, symbol, Some(slot), body)?;
        Self::block_result(Some(block), value, body)
    }

    /// The symbol of the class of type `slot`.
    fn typed_dict_symbol(&self, slot: TypeId, span: Span) -> Result<Symbol, SmeltError> {
        match self.ctx.krate.types.get(slot) {
            Some(&Type::Class { name, .. }) => Ok(name),
            _ => Err(SmeltError::unsupported(span, "internal error: a `TypedDict` is no class")),
        }
    }

    /// The construction from the entries of `display`, each of a key of its own.
    fn typed_dict_of_entries(&mut self, display: &ruff_python_ast::ExprDict, (known, slot): (&TypedDictClass, TypeId), body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let range = display.range;
        let mut keywords = Vec::new();
        let mut order = Vec::new();
        for item in &display.items {
            let Some(entry) = item.key.as_ref().and_then(literal_key).and_then(|text| known.entry(text)) else {
                continue;
            };
            keywords.push(keyword_argument(&entry.field, item.value.clone(), item.value.range()));
            order.push(entry.key.clone());
            if let Some(flag) = &entry.flag {
                let is_there = Expr::BooleanLiteral(ruff_python_ast::ExprBooleanLiteral { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, value: true });
                keywords.push(keyword_argument(flag, is_there, range));
            }
        }
        let declared = known.entries.iter().filter(|entry| order.contains(&entry.key)).map(|entry| &entry.key);
        if !declared.eq(order.iter()) {
            let keys = order.iter().map(|key| python_text(key)).collect::<Vec<_>>().join(", ");
            keywords.extend(synthesized_expression(&format!("[{keys}]"), range).map(|list| keyword_argument("smelt_order", list, range)));
        }
        let symbol = self.typed_dict_symbol(slot, self.span(range))?;
        let mut call = ruff_python_ast::ExprCall {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range_start: range.start(),
            func: Box::new(name_expr("smelt_made", range)),
            arguments: ruff_python_ast::Arguments { node_index: ruff_python_ast::AtomicNodeIndex::default(), range, args: Vec::new().into(), keywords: Vec::new().into() },
        };
        call.arguments.keywords = keywords.into();
        self.construction(&call, symbol, Some(slot), body)
    }

    /// The construction of a dictionary of the keys of `known` from `parts`, a later one
    /// before an earlier one.
    fn joined_source(&self, known: &TypedDictClass, parts: &[DisplayPart]) -> String {
        let mut arguments = String::new();
        for entry in &known.entries {
            let joined = parts.iter().fold(JoinedEntry::default(), |before, part| self.joined_entry(before, part, &entry.key));
            let Some(value) = joined.value else {
                continue;
            };
            // `CPython` has no such key here, and raises where it is read.
            let _ = write!(arguments, "{}={value}, ", entry.field);
            if let Some(flag) = &entry.flag {
                let _ = write!(arguments, "{flag}={}, ", joined.has.unwrap_or_else(|| "True".to_owned()));
            }
        }
        let keys = parts.iter().map(|part| match part {
            DisplayPart::Entry(key, _) => python_text(key),
            DisplayPart::Spread(held, _) => format!("*{held}.ordered_keys()"),
        });
        let listed = keys.collect::<Vec<_>>().join(", ");
        let spread = parts.iter().find_map(|part| if let DisplayPart::Spread(held, _) = part { Some(held) } else { None });
        let order = spread.map_or_else(|| listed_once(parts), |held| format!("{held}.joined_keys([{listed}])"));
        let rest = spread.filter(|_| self.typed_dicts.has_dynamic).map_or_else(String::new, |held| format!(", smelt_rest=None if {held}.smelt_rest is None else {held}.smelt_rest.copy()"));
        format!("smelt_made({arguments}smelt_order={order}{rest})")
    }

    /// Where the key `key` comes from once `part` follows what gave `before`.
    fn joined_entry(&self, before: JoinedEntry, part: &DisplayPart, key: &str) -> JoinedEntry {
        match part {
            DisplayPart::Entry(own, held) if own == key => JoinedEntry { value: Some(held.clone()), has: None },
            DisplayPart::Entry(..) => before,
            DisplayPart::Spread(held, class) => {
                let Some(entry) = self.typed_dict_entry(class, key) else {
                    return before;
                };
                let read = format!("{held}.{}", entry.field);
                if entry.is_required {
                    return JoinedEntry { value: Some(read), has: None };
                }
                let has = entry.flag.as_ref().map_or_else(|| format!("{read} is not None"), |flag| format!("{held}.{flag}"));
                match before {
                    JoinedEntry { value: None, .. } => JoinedEntry { value: Some(read), has: Some(has) },
                    JoinedEntry { value: Some(other), has: earlier } => JoinedEntry { value: Some(format!("({read} if {has} else {other})")), has: earlier.map(|test| format!("({has} or {test})")) },
                }
            }
        }
    }

    /// The dictionary read from the plain one `display` makes: a key of it is one
    /// that only running tells.
    fn typed_dict_read_from(&mut self, display: &ruff_python_ast::ExprDict, slot: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(display.range);
        if !self.typed_dicts.has_dynamic {
            return Err(SmeltError::unsupported(span, "a dictionary of a `TypedDict` is made of keys it declares"));
        }
        let (text, any) = (self.intern_type(Type::PyStr), self.intern_type(Type::PyValue));
        let plain_ty = self.intern_type(Type::Dict(text, any));
        let plain = self.expression_with_hint(&Expr::Dict(display.clone()), body, Some(plain_ty))?;
        let dynamic = self.at_dynamic_slot(plain, any, body)?;
        self.at_dynamic_slot(dynamic, slot, body)
    }
}

/// The keys of `parts`, none of which is a spread, each once, as a list.
fn listed_once(parts: &[DisplayPart]) -> String {
    let mut keys: Vec<String> = Vec::new();
    for part in parts {
        if let DisplayPart::Entry(key, _) = part {
            let text = python_text(key);
            if !keys.contains(&text) {
                keys.push(text);
            }
        }
    }
    format!("[{}]", keys.join(", "))
}

/// The entry of a display that `keyword`, an argument, is.
fn keyword_item(keyword: &ruff_python_ast::Keyword) -> ruff_python_ast::DictItem {
    let key = keyword.arg.as_ref().and_then(|name| synthesized_expression(&python_text(name.as_str()), name.range));
    ruff_python_ast::DictItem { key, value: keyword.value.clone() }
}

/// The name `expr` is.
fn expr_text(expr: &Expr) -> String {
    dotted_name(expr).unwrap_or_default()
}

/// Whether two literals are the same one.
fn is_same_literal(one: &Expr, other: &Expr) -> bool {
    ruff_python_ast::comparable::ComparableExpr::from(one) == ruff_python_ast::comparable::ComparableExpr::from(other)
}

/// The literals `pattern` matches. Empty when it matches anything else.
fn pattern_literals(pattern: &RuffPattern) -> Vec<&Expr> {
    match pattern {
        RuffPattern::MatchValue(literal) => vec![literal.value.as_ref()],
        RuffPattern::MatchAs(PatternMatchAs { pattern: Some(inner), .. }) => pattern_literals(inner),
        RuffPattern::MatchOr(alternatives) => {
            let each = alternatives.patterns.iter().map(pattern_literals).collect::<Vec<_>>();
            if each.iter().any(Vec::is_empty) { Vec::new() } else { each.concat() }
        }
        _ => Vec::new(),
    }
}

/// Puts expressions in the place of names.
struct NamedParts<'p> {
    /// Each name with what it stands for.
    parts: &'p [(&'p str, &'p Expr)],
}

impl ruff_python_ast::visitor::transformer::Transformer for NamedParts<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        let part = if let Expr::Name(name) = expr { self.parts.iter().find(|(written, _)| name.id.as_str() == *written) } else { None };
        match part {
            Some((_, held)) => *expr = Expr::clone(held),
            None => ruff_python_ast::visitor::transformer::walk_expr(self, expr),
        }
    }
}
