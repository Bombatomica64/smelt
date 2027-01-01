// `dict.fromkeys(keys, value)`: a dictionary of each key with one value.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// It is the comprehension a person writes for it, `{key: value for key in keys}`,
// with both arguments evaluated once: every key holds the same value, so a list
// given for it is shared by all. `OrderedDict.fromkeys` makes its own class of that
// dictionary. `defaultdict.fromkeys` is not read here: it makes a `defaultdict`
// without a factory, which the runtime has no class for.
//
// Without a value each key holds `None`. What the program stores under a key later
// counts for the type of a name that is given the dictionary (`empty_containers.rs`).

/// A call of `fromkeys`, by its parts.
struct FromKeys<'call> {
    /// The class of `collections` it is called on; `None` for `dict`.
    class: Option<PyCollectionClass>,
    /// The expression that names the class.
    owner: &'call Expr,
    /// The keys.
    keys: &'call Expr,
    /// The value of each, when one is given.
    value: Option<&'call Expr>,
}

impl ModuleBuilder<'_> {
    /// `call` as one of `fromkeys` on `dict` or on `OrderedDict`.
    fn keyed_alike<'call>(&self, call: &'call ruff_python_ast::ExprCall) -> Option<FromKeys<'call>> {
        let named = call.func.as_attribute_expr().filter(|named| named.attr.as_str() == "fromkeys")?;
        // `dict[str, int].fromkeys(..)` is the class with its arguments written.
        let owner = named.value.as_subscript_expr().map_or(&named.value, |generic| &generic.value);
        let class = self.py_collection_class_of(owner);
        let is_dict = || owner.as_name_expr().is_some_and(|name| name.id.as_str() == "dict" && !self.program_binds_name("dict"));
        let is_known = class.map_or_else(is_dict, |made| made == PyCollectionClass::OrderedDict);
        let (keys, given) = match call.arguments.args.as_ref() {
            [keys] => (keys, None),
            [keys, given] => (keys, Some(given)),
            _ => return None,
        };
        (is_known && call.arguments.keywords.is_empty() && !keys.is_starred_expr()).then_some(FromKeys { class, owner, keys, value: given })
    }

    /// Lower a call of `fromkeys` in a slot of type `expected`.
    fn keyed_alike_expression(&mut self, made: &FromKeys<'_>, range: TextRange, expected: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(range);
        let slot = expected.map(|hint| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, hint).0);
        let entries = slot.and_then(|ty| match self.ctx.krate.types.get(ty) {
            Some(&Type::Dict(key, value)) => Some((key, value)),
            _ => self.py_collection_of(ty).filter(|held| Some(held.class) == made.class).map(|held| (held.first, held.value)),
        });
        let block = body.push_block(span);
        let lowered_keys = self.expression(made.keys, body)?;
        let keys = self.held_argument(lowered_keys, body, block);
        let value = match made.value {
            Some(given) if !given.is_literal_expr() => {
                let lowered = self.expression_with_hint(given, body, entries.map(|(_, value)| value))?;
                name_expr(&self.held_argument(lowered, body, block), given.range())
            }
            Some(literal) => literal.clone(),
            None => Expr::NoneLiteral(ruff_python_ast::ExprNoneLiteral { range, node_index: ruff_python_ast::AtomicNodeIndex::NONE }),
        };
        let mut display = synthesized_expression(&format!("{{__smelt_key: None for __smelt_key in {keys}}}"), range)
            .ok_or_else(|| SmeltError::unsupported(span, "internal: the entries of `fromkeys` are no expression"))?;
        if let Expr::DictComp(comprehension) = &mut display {
            *comprehension.value = value;
        }
        let hint = entries.map(|(key, item)| self.intern_type(Type::Dict(key, item)));
        if made.class.is_none() {
            let dict = self.expression_with_hint(&display, body, hint)?;
            return Self::block_result(Some(block), dict, body);
        }
        let mut wrapped = synthesized_expression("made(None)", range)
            .ok_or_else(|| SmeltError::unsupported(span, "internal: the class of `fromkeys` is no expression"))?;
        if let Expr::Call(call) = &mut wrapped {
            *call.func = made.owner.clone();
            if let Some(last) = call.arguments.args.last_mut() {
                *last = display;
            }
        }
        let dict = self.expression_with_hint(&wrapped, body, slot)?;
        Self::block_result(Some(block), dict, body)
    }
}
