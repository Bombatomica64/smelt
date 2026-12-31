// Type helper functions for `ModuleBuilder`.
// Included into lowering.rs via include!, so this file uses plain comments.
impl ModuleBuilder<'_> {
    // -----------------------------------------------------------------------
    // Type helpers
    // -----------------------------------------------------------------------

    /// The type of the attribute `field` of a `receiver_ty`.
    fn field_type(&mut self, receiver_ty: TypeId, field: Symbol) -> Result<TypeId, SmeltError> {
        let storage = self.field_storage_type(receiver_ty, field)?;
        match self.ctx.krate.types.get(self.held_as(receiver_ty)) {
            Some(&Type::Class { name, .. }) if self.may_be_unset(name, field) => Ok(self.stored_value_type(storage)),
            _ => Ok(storage),
        }
    }

    /// The type of the attribute `field` of the class `class_name`.
    fn field_type_on_class(&self, class_name: Symbol, field: Symbol) -> Option<TypeId> {
        let storage = self.field_storage_on_class(class_name, field)?;
        Some(if self.may_be_unset(class_name, field) { self.stored_value_type(storage) } else { storage })
    }

    /// The type the field `field` of a `receiver_ty` keeps its attribute as.
    fn field_storage_type(&mut self, held_ty: TypeId, field: Symbol) -> Result<TypeId, SmeltError> {
        let receiver_ty = self.held_as(held_ty);
        match self.ctx.krate.types.get(receiver_ty) {
            Some(Type::Class { name, .. }) => self
                .declared_field(*name, field)
                .map(|(owner, ty)| self.member_type(receiver_ty, owner, ty))
                .ok_or_else(|| {
                    let field_name = self.ctx.krate.symbols.get(field).unwrap_or("<unknown>");
                    SmeltError::unsupported(
                        Span::new(self.file_id, 0, 0),
                        format!("unknown class field `{field_name}`"),
                    )
                }),
            _ => Err(SmeltError::unsupported(
                Span::new(self.file_id, 0, 0),
                "attribute access is only supported on class instances",
            )),
        }
    }

    /// The type the field `field` of the class `class_name` keeps its attribute
    /// as.
    fn field_storage_on_class(&self, class_name: Symbol, field: Symbol) -> Option<TypeId> {
        self.declared_field(class_name, field).map(|(_, ty)| ty)
    }

    /// Find a field on a class, walking its bases (first base first): the
    /// class declaring it, and the type written
    /// there, as it is kept.
    fn declared_field(&self, class_name: Symbol, field: Symbol) -> Option<(Symbol, TypeId)> {
        if let Some(class_name_text) = self.ctx.krate.symbols.get(class_name)
            && let Some(field_ty) = self
                .class_fields
                .get(class_name_text)
                .and_then(|fields| fields.iter().find(|item| item.name == field))
                .map(|item| item.ty)
        {
            return Some((class_name, field_ty));
        }
        // A protocol-typed value exposes the protocol's declared attributes.
        if let Some((_, attributes)) = self.protocol_members(class_name)
            && let Some((owner, attribute)) = attributes.iter().find(|(_, attribute)| attribute.name == field)
        {
            return Some((*owner, attribute.ty));
        }
        self.ctx.krate.items.iter().find_map(|item| {
            let Item::Class(class) = item else {
                return None;
            };
            if class.name != class_name {
                return None;
            }
            class
                .descriptors
                .iter()
                .find(|descriptor| descriptor.name == field)
                .map(|descriptor| descriptor.read_ty)
                .or_else(|| {
                    class
                        .fields
                        .iter()
                        .find(|class_field| class_field.name == field)
                        .map(|class_field| class_field.ty)
                })
                .map(|ty| (class_name, ty))
                .or_else(|| {
                    class
                        .program_bases()
                        .into_iter()
                        .find_map(|base| self.declared_field(base, field))
                })
        })
    }

    /// Infer the element type of an index access on `receiver_ty`.
    fn index_type(&self, receiver_ty: TypeId) -> Result<TypeId, SmeltError> {
        match self.ctx.krate.types.get(receiver_ty) {
            Some(Type::List(elem)) | Some(Type::Set(elem)) => Ok(*elem),
            Some(Type::Dict(_, val)) => Ok(*val),
            Some(Type::PyStr) => Ok(receiver_ty),
            Some(Type::Tuple(items)) => items.first().copied().ok_or_else(|| {
                SmeltError::unsupported(
                    Span::new(self.file_id, 0, 0),
                    "cannot index an empty tuple",
                )
            }),
            _ => Err(SmeltError::unsupported(
                Span::new(self.file_id, 0, 0),
                "subscript access requires a list, set, dict, tuple, or string",
            )),
        }
    }

    /// Lower a tuple subscript when the index is a static integer literal.
    fn tuple_index_subscript(
        &self,
        tuple_ty: TypeId,
        index_expr: &Expr,
        span: Span,
    ) -> Result<Option<(usize, TypeId)>, SmeltError> {
        let Some(items) = self.ctx.krate.types.get(tuple_ty).and_then(|ty| {
            if let Type::Tuple(items) = ty {
                Some(items.clone())
            } else {
                None
            }
        }) else {
            return Ok(None);
        };
        let Some(raw_index) = Self::static_int_literal(index_expr)? else {
            return Err(SmeltError::unsupported(
                span,
                "tuple indexing requires a static integer index",
            ));
        };
        let index = Self::normalize_tuple_index(raw_index, items.len(), span)?;
        let ty = items[index];
        Ok(Some((index, ty)))
    }

    /// Extract a signed integer literal without lowering it into the HIR body.
    fn static_int_literal(expr: &Expr) -> Result<Option<i64>, SmeltError> {
        match expr {
            Expr::NumberLiteral(number) => match &number.value {
                Number::Int(value) => value.as_i64().map(Some).ok_or_else(|| {
                    SmeltError::unsupported(
                        Span::new(FileId(0), 0, 0),
                        "integer literal out of i64 range",
                    )
                }),
                Number::Float(_) | Number::Complex { .. } => Ok(None),
            },
            Expr::UnaryOp(unary) if unary.op == RuffUnaryOp::USub => {
                let Expr::NumberLiteral(number) = unary.operand.as_ref() else {
                    return Ok(None);
                };
                match &number.value {
                    Number::Int(value) => value
                        .as_i64()
                        .and_then(i64::checked_neg)
                        .map(Some)
                        .ok_or_else(|| {
                            SmeltError::unsupported(
                                Span::new(FileId(0), 0, 0),
                                "integer literal out of i64 range",
                            )
                        }),
                    Number::Float(_) | Number::Complex { .. } => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// Normalize a Python tuple index and reject out-of-range indexes.
    fn normalize_tuple_index(index: i64, len: usize, span: Span) -> Result<usize, SmeltError> {
        let len_i64 = i64::try_from(len)
            .map_err(|_err| SmeltError::unsupported(span, "tuple length does not fit in i64"))?;
        let normalized = if index < 0 {
            len_i64
                .checked_add(index)
                .ok_or_else(|| SmeltError::unsupported(span, "tuple index is out of range"))?
        } else {
            index
        };
        if normalized < 0 || normalized >= len_i64 {
            return Err(SmeltError::unsupported(span, "tuple index is out of range"));
        }
        usize::try_from(normalized)
            .map_err(|_err| SmeltError::unsupported(span, "tuple index is out of range"))
    }

    /// The type of what a loop over an `iter_ty` binds, `None` for what has no
    /// items. The items of a tuple may be of several types: it binds their
    /// union, as a loop over a list of them does.
    fn iter_item_type(&mut self, iter_ty: TypeId, span: Span) -> Result<Option<TypeId>, SmeltError> {
        Ok(match self.ctx.krate.types.get(iter_ty) {
            Some(Type::List(elem) | Type::Set(elem)) => Some(*elem),
            Some(Type::Dict(key, _)) => Some(*key),
            Some(Type::Tuple(items)) => {
                let mut distinct = Vec::new();
                for item in items {
                    if !distinct.contains(item) {
                        distinct.push(*item);
                    }
                }
                match distinct.as_slice() {
                    // No item of any type.
                    [] => Some(self.intern_type(Type::UNDEFINED)),
                    [only] => Some(*only),
                    _ => Some(self.union_from_types(distinct, span)?),
                }
            }
            Some(Type::PyStr) => Some(iter_ty),
            Some(Type::Generator { yield_ty, .. }) => Some(*yield_ty),
            Some(Type::Class { .. }) if self.is_read_as_items(iter_ty) => {
                let items = self.viewed_type(iter_ty);
                self.iter_item_type(items, span)?
            }
            Some(Type::Class { .. }) => self.py_collection_item_type(iter_ty),
            _ => None,
        })
    }

    /// Return the indexed element type for fixed-size tuple hints.
    fn tuple_element_type(&self, tuple_ty: TypeId, index: usize) -> Option<TypeId> {
        match self.ctx.krate.types.get(tuple_ty) {
            Some(Type::Tuple(items)) => items.get(index).copied(),
            _ => None,
        }
    }

    /// Return the repeated element type for list hints.
    fn list_element_type(&self, list_ty: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(list_ty) {
            Some(Type::List(elem) | Type::Set(elem)) => Some(*elem),
            _ => None,
        }
    }

    /// Wrap a Python async return annotation in the shared HIR future type.
    fn future_type(&mut self, inner: TypeId) -> TypeId {
        match self.ctx.krate.types.get(inner) {
            Some(Type::Future(_)) => inner,
            _ => self.intern_type(Type::Future(inner)),
        }
    }

    /// Extract the output type from a HIR future type.
    fn future_inner_type(&self, ty: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Future(inner)) => Some(*inner),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Built-in items
    // -----------------------------------------------------------------------

    /// Ensure the `print` built-in item exists in the crate and return its id.
    fn ensure_print_item(&mut self, span: Span) -> ItemId {
        if let Some(&id) = self.items.get(smelt_hir::CONSOLE_LOG_SYMBOL) {
            return id;
        }
        let name = self.intern_name(smelt_hir::CONSOLE_LOG_SYMBOL);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let item = Item::Function(Function {
            name,
            span,
            // Synthetic type-helper function carries no type params.
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: None,
            length: None,
return_ty: none_ty,
            is_async: false,
            is_test: false,
            body: None,
            owner: FunctionOwner::Module,
        });
        let id = self.ctx.krate.push_item(item);
        self.items
            .insert(smelt_hir::CONSOLE_LOG_SYMBOL.to_owned(), id);
        id
    }

    // -----------------------------------------------------------------------
    // Interning helpers
    // -----------------------------------------------------------------------

    /// Intern a source-level identifier name.
    fn intern_name(&mut self, name: &str) -> Symbol {
        // A verbatim symbol is what Python always interned, and what the
        // TypeScript frontend interns a TYPE name as (`class Point`), so it
        // wins. Otherwise the name is shared with TypeScript: a TS class's
        // `labelText` field is the symbol TypeScript interned, and a Python
        // `labelText` is the one TypeScript reuses (see `intern_shared`).
        let symbols = &mut self.ctx.krate.symbols;
        symbols
            .lookup_rendered(name, name)
            .unwrap_or_else(|| symbols.intern_shared(name, name))
    }

    /// The module is read from `text`, not from its source.
    pub(crate) fn read_from(&mut self, text: Option<crate::distinct_classes::ModuleText>) {
        self.changed_text = text;
    }

    /// Record the name that the source gives the class `class`, when another
    /// class has the same one (`distinct_classes.rs`).
    fn record_written_name(&mut self, class: &str) {
        if let Some(written) = self.program_classes.distinct_classes().written_name(class) {
            let symbol = self.intern_name(class);
            self.ctx.krate.names.record(symbol, written);
        }
    }

    /// Intern a name this lowering mints itself (`__smelt_super`,
    /// `smelt_global_init$x$0`): a [`smelt_hir::SymbolOrigin::Synthesized`]
    /// symbol, whose reserved `smelt` spelling the code generator keeps.
    fn intern_synthesized_name(&mut self, name: &str) -> Symbol {
        self.ctx.krate.symbols.intern_synthesized(&smelt_hir::SynthesizedName::new(name))
    }

    /// Intern an HIR type and return its canonical ID.
    fn intern_type(&mut self, ty: Type) -> TypeId {
        self.ctx.krate.types.intern(ty)
    }

    /// Erase a value to `Type::Unknown` for `reason`, recording the decision
    /// at `span` in [`smelt_hir::Crate::erasures`].
    ///
    /// Design adapted from Bun's `--aot` (oven-sh/bun#45631),
    /// `src/sema/aot_rules.rs`: the reason is named where the erasure is
    /// decided, so reports can explain each erased value by source line.
    fn erase(&mut self, reason: smelt_hir::ErasureReason, span: Span, detail: &str) -> TypeId {
        self.ctx
            .krate
            .erasures
            .push(smelt_hir::ErasureRecord::new(reason, span, detail));
        self.intern_type(Type::Unknown)
    }

    /// The type of a value whose static type the source declines to give
    /// ([`Type::PyValue`]), recording why at `span`.
    fn python_value(&mut self, reason: smelt_hir::ErasureReason, span: Span, detail: &str) -> TypeId {
        self.ctx
            .krate
            .erasures
            .push(smelt_hir::ErasureRecord::new(reason, span, detail));
        self.intern_type(Type::PyValue)
    }

    // -----------------------------------------------------------------------
    // Span helpers
    // -----------------------------------------------------------------------

    /// Convert a Ruff text range to an HIR span in the current file.
    fn span(&self, range: TextRange) -> Span {
        range_to_span(self.file_id, self.changed_text.as_ref().map_or(range, |text| text.written_range(range)))
    }
}
