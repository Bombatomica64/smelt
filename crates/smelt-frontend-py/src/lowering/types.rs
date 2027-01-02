/// Who declares a return annotation, which decides whether `ty`'s inference
/// may refine it (see [`ModuleBuilder::resolve_return_ty`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReturnOwner {
    /// A module-level or nested function: no other declaration must agree with it.
    Function,
    /// A class method: overriding methods share its declared contract.
    Method,
}

impl ModuleBuilder<'_> {
    // -----------------------------------------------------------------------
    // Type annotation lowering
    // -----------------------------------------------------------------------

    /// Resolve a function/method return type, reconciling any source-declared
    /// annotation with `ty`'s inferred *actual* returned type.
    ///
    /// The reconciliation is **annotation-respecting**: an explicit source
    /// contract is honoured and is never widened just because `ty` infers a
    /// broader type for the body. Behaviour, in order:
    ///
    /// * No annotation → use `ty`'s inferred return type; `None` if `ty` could
    ///   not resolve one (the caller then raises the explicit-annotation error).
    /// * Annotation present → lower it to `declared`, then:
    ///   * `ty` resolved nothing, or resolved the same type → keep `declared`.
    ///   * `declared` is assignable to `ty`'s inferred type — i.e. the
    ///     annotation is an equal-or-narrower, still-valid description of what
    ///     the body returns (e.g. `-> float` while `ty` infers `int | float`)
    ///     → keep `declared`: an annotated `-> float` must stay `f64`, not
    ///     degrade into an erased union.
    ///   * Otherwise `ty` inferred a strictly narrower / genuinely more precise
    ///     type than the annotation (`declared` is *not* assignable to it, e.g.
    ///     an annotation of `object`/`float` while the body only ever returns
    ///     `int`) → prefer `ty`'s refinement, unless the declared type is a
    ///     CONTRACT the refinement would break:
    ///     * on a method ([`ReturnOwner::Method`]), whose declared return type
    ///       is what overrides and overridden methods must agree on: a base
    ///       `-> float` returning `0` refined to `int` diverges from a subclass
    ///       override that returns `1.5`;
    ///     * when either side is a mutable container (`list[float]` returning
    ///       `[1]` refined to `list[int]`): containers are invariant, so the
    ///       caller's later `append(1.5)` needs the declared element type.
    ///
    /// The `func` node's start offset is the key `smelt-py-types` records return
    /// types under.
    fn resolve_return_ty(
        &mut self,
        func: &StmtFunctionDef,
        annotation: Option<&Expr>,
        owner: ReturnOwner,
    ) -> Option<TypeId> {
        let inferred = self
            .resolved_types
            .return_type_at(func.start())
            .map(ToOwned::to_owned)
            .and_then(|spelling| self.resolved_spelling_to_hir(&spelling));
        match annotation {
            None => inferred.map(|ty| self.kept_binding(func.name.range, ty).unwrap_or(ty)),
            Some(ann) => {
                let declared = self.annotation_to_hir(ann).ok()?;
                // `ty` says `int` of a member the function answers.
                if self.program_classes.kept_members.keeps_within(&self.path, ann.range()) {
                    return Some(declared);
                }
                Some(match inferred {
                    // A genuine refinement: `ty` inferred a strictly narrower
                    // type than the annotation, so the annotation is not a valid
                    // (equal-or-narrower) description of it. Follow `ty`.
                    Some(inferred_ty)
                        if inferred_ty != declared
                            // A body without a `return` of a value, where the
                            // annotation takes no `None`, never ends.
                            && !matches!(self.ctx.krate.types.get(inferred_ty), Some(Type::None(_)))
                            && owner == ReturnOwner::Function
                            && !self.contains_mutable_container(declared)
                            && !self.contains_mutable_container(inferred_ty)
                            && self.keeps_tuples(inferred_ty, declared)
                            && !self.type_assignable_to(declared, inferred_ty) =>
                    {
                        inferred_ty
                    }
                    // No inference, an identical type, or the annotation is a
                    // still-valid equal-or-narrower contract: respect the
                    // explicit annotation and never widen it.
                    _ => declared,
                })
            }
        }
    }

    /// Whether each tuple that `inferred` may be is one that `declared` names. The body
    /// makes its tuples at the types it declares, and `tuple[int, None]` is stored as
    /// another type than `tuple[int, str | None]`.
    fn keeps_tuples(&self, inferred: TypeId, declared: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let members = |ty| types.get(ty).and_then(|kind| self.union_like_members(kind)).unwrap_or_else(|| vec![ty]);
        let named = members(declared);
        members(inferred).iter().all(|member| !matches!(types.get(*member), Some(Type::Tuple(_))) || named.contains(member))
    }

    /// Whether `ty` is or holds a mutable, hence invariant, container: a
    /// list, dict or set, at any depth of an optional, union or tuple.
    fn contains_mutable_container(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(_) | Type::Dict(..) | Type::Set(_)) => true,
            Some(Type::Optional(inner, _)) => self.contains_mutable_container(*inner),
            Some(Type::Union(members) | Type::Tuple(members)) => {
                members.clone().into_iter().any(|member| self.contains_mutable_container(member))
            }
            _ => false,
        }
    }

    /// Whether the `value` HIR type is assignable to (a subtype of, or equal to)
    /// the `target` HIR type under the subset of Python typing rules the frontend
    /// needs to reconcile annotations with `ty`'s inference.
    ///
    /// This is intentionally narrow and conservative — it exists only to decide
    /// whether an explicit annotation remains a valid description of `ty`'s
    /// inferred type, so it errs toward `false` for shapes it does not model:
    ///
    /// * Equal types are assignable.
    /// * `int` is assignable to `float` (Python's numeric tower).
    /// * `value` is assignable to a `Union`/`Optional` `target` when it is
    ///   assignable to at least one member (Optional is treated as `T | None`).
    /// * A `Union`/`Optional` `value` is assignable to `target` when *every*
    ///   member is assignable to `target`.
    ///
    /// Anything else (containers, functions, unrelated classes) is only
    /// assignable when structurally equal. Returning `false` on the unmodelled
    /// cases is safe: the caller then keeps the explicit annotation rather than
    /// widening, which is the conservative choice for a source contract.
    fn type_assignable_to(&self, value: TypeId, target: TypeId) -> bool {
        if value == target {
            return true;
        }
        let types = &self.ctx.krate.types;
        let (Some(value_kind), Some(target_kind)) = (types.get(value), types.get(target)) else {
            return false;
        };

        // Python numeric widening: an `int` value satisfies a `float` contract.
        if is_int_like(value_kind) && is_float_like(target_kind) {
            return true;
        }

        // A union/optional on the value side is assignable only when every member
        // is; an `Optional(T)` (`T | None`) member must include `None` so it is
        // not silently narrowed to `T`.
        if let Some(members) = self.union_like_members(value_kind) {
            return members
                .into_iter()
                .all(|member| self.type_assignable_to(member, target));
        }

        // A union/optional on the target side accepts the value when any member
        // does.
        if let Some(members) = self.union_like_members(target_kind) {
            return members
                .into_iter()
                .any(|member| self.type_assignable_to(value, member));
        }

        false
    }

    /// Flatten a `Union`/`Optional` type into its member [`TypeId`]s, or `None`
    /// when `ty` is not a union-like type.
    ///
    /// `Optional(T)` expands to `[T, None]` so an optional on the assignable-to
    /// *source* side is not silently narrowed by dropping its `None` arm. The
    /// `None` member is looked up read-only from the interner; if no `Type::None`
    /// has been interned (it always has in practice, being pervasive) the inner
    /// type is returned alone.
    fn union_like_members(&self, ty: &Type) -> Option<Vec<TypeId>> {
        match ty {
            Type::Union(members) => Some(members.clone()),
            Type::Optional(inner, absence) => {
                let mut members = vec![*inner];
                if let Some(none_id) = self.find_interned_type(&Type::None(*absence)) {
                    members.push(none_id);
                }
                Some(members)
            }
            _ => None,
        }
    }

    /// Find the [`TypeId`] of an already-interned type without mutating the
    /// interner. Read-only counterpart to [`Self::intern_type`] used by the
    /// annotation/inference reconciliation, which must stay `&self`.
    fn find_interned_type(&self, needle: &Type) -> Option<TypeId> {
        let idx = self
            .ctx
            .krate
            .types
            .all()
            .iter()
            .position(|existing| existing == needle)?;
        u32::try_from(idx).ok().map(TypeId)
    }

    /// Return the `ty`-resolved HIR type for parameter `p`, if `ty` resolved a
    /// representable type for it.
    ///
    /// Used when the source omits the parameter's annotation. The
    /// key is the parameter node's start offset, matching how `smelt-py-types`
    /// records resolved parameter types.
    fn resolved_param_ty(&mut self, p: &ruff_python_ast::Parameter) -> Option<TypeId> {
        let spelling = self.resolved_types.param_type_at(p.start())?.to_owned();
        self.resolved_spelling_to_hir(&spelling)
    }

    /// The type of a parameter without an annotation: what `ty` resolves for it,
    /// else any value.
    fn unannotated_param_ty(&mut self, p: &ruff_python_ast::Parameter) -> TypeId {
        self.resolved_param_ty(p).unwrap_or_else(|| self.python_value(smelt_hir::ErasureReason::MissingAnnotation, self.span(p.range), p.name.as_str()))
    }

    /// Lower a `ty`-resolved type *spelling* (a canonical Python type string
    /// such as `"int"`, `"list[int]"`, or `"str | None"`) to a HIR [`TypeId`].
    ///
    /// The spelling is re-parsed as a Python annotation expression and routed
    /// through the same [`Self::annotation_to_hir`] path source annotations use,
    /// so unions, `list[T]`, custom classes, etc. all lower identically to hand-
    /// written annotations. Returns `None` if the spelling does not parse or
    /// lands on an annotation form the frontend cannot lower, letting the caller
    /// fall back to its explicit-annotation requirement (an explicit boundary,
    /// never a silent widening).
    fn resolved_spelling_to_hir(&mut self, spelling: &str) -> Option<TypeId> {
        let written = with_parameter_lists_written(spelling);
        let parsed = ruff_python_parser::parse_expression(written.as_deref().unwrap_or(spelling)).ok()?;
        let expr = parsed.syntax().body.as_ref();
        if self.mentions_builtin_iterator_class(expr) {
            return None;
        }
        let mut spelled = expr.clone();
        if !self.tuple_classes.is_empty() {
            let grouping = TupleClasses { classes: &self.tuple_classes, aliases: &self.tuple_aliases, param: None };
            ruff_python_ast::visitor::transformer::Transformer::visit_expr(&grouping, &mut spelled);
        }
        if !self.spec_classes.is_empty() {
            let classes = self.spec_classes.keys().cloned().collect();
            let packing = SpecClasses { classes: &classes, spec: None, packed: HashSet::new() };
            ruff_python_ast::visitor::transformer::Transformer::visit_expr(&packing, &mut spelled);
        }
        // No annotation of the program stands where the spelling has its parts.
        let enclosing = std::mem::replace(&mut self.annotation_writer, AnnotationWriter::Checker);
        let lowered = self.annotation_to_hir(&spelled).ok();
        self.annotation_writer = enclosing;
        lowered
    }

    /// Whether a `ty` type spelling names one of the builtin iterator classes
    /// (`enumerate[int]`, `zip[tuple[int, str]]`, `map[str]`, `filter[int]`,
    /// `reversed[int]`, and `itertools`' `chain[int]`, `groupby[K, V]`, ...)
    /// the program does not rebind. The calls that produce
    /// them lower to a list or to a lazy generator
    /// (`lowering/lazy_iteration.rs`), never to an instance of that class, so
    /// the spelling has no HIR type and a binding takes its value's type.
    fn mentions_builtin_iterator_class(&self, expr: &Expr) -> bool {
        /// Finds a builtin iterator class name.
        struct Finder<'a, 'b>(&'a ModuleBuilder<'b>, bool);
        impl<'c> ruff_python_ast::visitor::Visitor<'c> for Finder<'_, '_> {
            fn visit_expr(&mut self, expr: &'c Expr) {
                if let Expr::Name(name) = expr
                    && matches!(name.id.as_str(), "enumerate" | "zip" | "map" | "filter" | "reversed")
                    && !self.0.program_binds_name(name.id.as_str())
                {
                    self.1 = true;
                }
                // `itertools`' iterator classes (`chain[int]`, `groupby[str, int]`,
                // a group's `_grouper[...]`) are lazy generators too
                // (`lowering/stdlib_itertools.rs`): bound by `from itertools
                // import`, or not bound at all after `import itertools`.
                if let Expr::Name(name) = expr
                    && let Some(class) = ITERTOOLS_ITERATOR_CLASSES.iter().find(|class| **class == name.id.as_str())
                    && (*class == "_grouper"
                        || !self.0.program_binds_name(class)
                        || self.0.import_aliases.get(*class).is_some_and(|target| *target == format!("itertools.{class}")))
                {
                    self.1 = true;
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        let mut finder = Finder(self, false);
        ruff_python_ast::visitor::Visitor::visit_expr(&mut finder, expr);
        finder.1
    }

    /// Lower a Python type annotation expression to a HIR [`TypeId`].
    fn annotation_to_hir(&mut self, annotation: &Expr) -> Result<TypeId, SmeltError> {
        if let Some(class) = self.library_class_annotation(annotation) {
            return Ok(class);
        }
        if let Some(container) = self.bare_py_collection_annotation(annotation) {
            return Ok(container);
        }
        if let Some(view) = self.view_annotation(annotation)? {
            return Ok(view);
        }
        if let Some(container) = self.abstract_collection_annotation(annotation)? {
            return Ok(container);
        }
        if let Expr::Name(name) = annotation {
            self.name_annotation(name.id.as_str(), name.range)
        } else if let Expr::StringLiteral(name) = annotation {
            // A string annotation is a forward reference (PEP 484): its text is
            // an annotation expression, evaluated later -- `"Node"`, but also
            // `"Node | None"` or `"list[Node]"`. A plain name keeps the name
            // path; anything else is parsed and lowered as the expression it
            // spells, with spans pointing at the string.
            let text = name.value.to_str();
            match ruff_python_parser::parse_expression(text) {
                Ok(parsed) if !matches!(parsed.syntax().body.as_ref(), Expr::Name(_)) => {
                    let inner = parsed.syntax().body.as_ref().clone();
                    self.annotation_to_hir(&relocated_annotation(inner, name.range))
                }
                _ => self.name_annotation(text, name.range),
            }
        } else if let Expr::NoneLiteral(_) = annotation {
            Ok(self.intern_type(Type::UNDEFINED))
        } else if let Expr::Attribute(attr) = annotation {
            // A hoisted nested class keeps its qualified name (`Outer.Inner`);
            // any other chain is a module member (`typing.Optional[T]`).
            match self.annotated_nested_class(annotation) {
                Some(nested) => self.name_annotation(&nested, attr.range),
                None => self.name_annotation(attr.attr.as_str(), attr.range),
            }
        } else if let Expr::Subscript(sub) = annotation {
            self.subscript_annotation(sub)
        } else if let Expr::BinOp(b) = annotation {
            // PEP 604: `T | U`
            if b.op == Operator::BitOr {
                self.bitor_annotation(annotation)
            } else if b.op == Operator::MatMult
                && let Expr::Name(param) = b.left.as_ref()
                && self.function_type_params.names.iter().any(|known| *known == param.id.as_str())
            {
                // `ty` spells a type parameter with its owner: `T@Tree`.
                self.name_annotation(param.id.as_str(), param.range)
            } else {
                Err(SmeltError::unsupported(
                    self.span(annotation.range()),
                    "unsupported type annotation form",
                ))
            }
        } else if let Expr::Tuple(t) = annotation {
            // Bare tuple in annotation position (e.g. inside Callable)
            let items = t
                .elts
                .iter()
                .map(|e| self.annotation_to_hir(e))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(self.intern_type(Type::Tuple(items)))
        } else {
            Err(SmeltError::unsupported(
                self.span(annotation.range()),
                "unsupported type annotation form",
            ))
        }
    }

    /// Split a type-alias statement into its declared name and aliased type
    /// expression, or `None` when the statement is not an alias.
    ///
    /// Three spellings are recognized, all of which are unambiguously
    /// type-level in valid typed Python:
    ///
    /// * `Result: TypeAlias = Ok | Err` — the explicit PEP 613 annotation;
    /// * `type Result = Ok | Err` — the PEP 695 statement;
    /// * `Result = Union[Ok, Err]` / `Result = Ok | Err` — the pre-3.12 idiom,
    ///   accepted only when the right-hand side is itself a type expression
    ///   (`Union[..]`/`Optional[..]`/`Callable[..]`/`Literal[..]` or a PEP 604 `|` chain), so an ordinary
    ///   value assignment is never mistaken for an alias.
    pub(crate) fn type_alias_parts(stmt: &Stmt) -> Option<(&str, &Expr)> {
        /// Whether an annotation names PEP 613's `TypeAlias`.
        fn is_type_alias_marker(annotation: &Expr) -> bool {
            match annotation {
                Expr::Name(name) => name.id.as_str() == "TypeAlias",
                Expr::Attribute(attribute) => attribute.attr.as_str() == "TypeAlias",
                Expr::StringLiteral(literal) => literal.value.to_str() == "TypeAlias",
                _ => false,
            }
        }

        /// Whether an expression is unambiguously a *type* expression.
        ///
        /// Only the forms that cannot appear as ordinary program data: a
        /// `Union[..]`/`Optional[..]`/`Callable[..]`/`Literal[..]` subscript,
        /// one of a builtin container (`dict[str, int]`), or a PEP 604 `A | B` chain of
        /// type names.
        fn is_type_expression(value: &Expr) -> bool {
            match value {
                Expr::Subscript(subscript) => matches!(
                    expr_type_name(&subscript.value),
                    Some("Union" | "Optional" | "Callable" | "Literal" | "list" | "dict" | "set" | "frozenset" | "tuple" | "type")
                ),
                Expr::BinOp(binary) => {
                    binary.op == Operator::BitOr
                        && is_type_operand(&binary.left)
                        && is_type_operand(&binary.right)
                }
                _ => false,
            }
        }

        /// One side of a PEP 604 union: a name, a qualified name, `None`, a
        /// subscripted generic, or a nested union.
        fn is_type_operand(value: &Expr) -> bool {
            match value {
                Expr::Name(_) | Expr::Attribute(_) | Expr::NoneLiteral(_) => true,
                Expr::Subscript(_) => true,
                Expr::BinOp(binary) => {
                    binary.op == Operator::BitOr
                        && is_type_operand(&binary.left)
                        && is_type_operand(&binary.right)
                }
                _ => false,
            }
        }

        match stmt {
            // `type Result = Ok | Err` (PEP 695).
            Stmt::TypeAlias(alias) => match alias.name.as_ref() {
                Expr::Name(name) => Some((name.id.as_str(), alias.value.as_ref())),
                _ => None,
            },
            // `Result: TypeAlias = Ok | Err` (PEP 613).
            Stmt::AnnAssign(assign) => {
                let Expr::Name(target) = assign.target.as_ref() else {
                    return None;
                };
                if !is_type_alias_marker(&assign.annotation) {
                    return None;
                }
                assign
                    .value
                    .as_deref()
                    .map(|value| (target.id.as_str(), value))
            }
            // `Result = Union[Ok, Err]` (pre-3.12 idiom).
            Stmt::Assign(assign) => {
                let [Expr::Name(target)] = assign.targets.as_slice() else {
                    return None;
                };
                is_type_expression(&assign.value)
                    .then(|| (target.id.as_str(), assign.value.as_ref()))
            }
            _ => None,
        }
    }

    /// `IntPred = Pred[int]`: the assignment of an alias of this module at
    /// given arguments, which is an alias itself (a subscripted alias is never
    /// program data).
    fn alias_of_alias_parts<'a>(&self, stmt: &'a Stmt) -> Option<(&'a str, &'a Expr)> {
        let Stmt::Assign(assign) = stmt else {
            return None;
        };
        let ([Expr::Name(target)], Expr::Subscript(subscript)) = (assign.targets.as_slice(), assign.value.as_ref()) else {
            return None;
        };
        expr_type_name(&subscript.value)
            .is_some_and(|base| self.type_aliases.contains_key(base))
            .then(|| (target.id.as_str(), assign.value.as_ref()))
    }

    /// Register a module-level type alias, returning whether the statement was
    /// one.
    ///
    /// The aliased type is lowered eagerly through the ordinary annotation path,
    /// so `Result: TypeAlias = Ok | Err` resolves to the same `Type::Union` an
    /// inline `Ok | Err` annotation produces — which is what lets a method call
    /// on a `Result` receiver dispatch across the union's arms.
    ///
    /// A right-hand side the annotation lowerer cannot represent is skipped
    /// rather than reported: the alias then stays unresolved and any *use* of it
    /// reports at the use site, where the diagnostic points at real code.
    fn register_type_alias_statement(&mut self, stmt: &Stmt) -> bool {
        let Some((name, value)) = Self::type_alias_parts(stmt).or_else(|| self.alias_of_alias_parts(stmt)) else {
            return false;
        };
        let name = name.to_owned();
        let mut param_names = match stmt {
            Stmt::TypeAlias(alias) => Self::declared_type_param_names(alias.type_params.as_deref()),
            _ => Vec::new(),
        };
        self.collect_alias_params(value, &mut param_names);
        let params: Vec<_> = param_names.iter().map(|param| self.intern_name(param)).collect();
        // The alias's parameters are its own while its right-hand side lowers.
        let enclosing = std::mem::replace(&mut self.function_type_params, ScopedParams::of(param_names));
        let aliased = self.annotation_to_hir(value);
        self.function_type_params = enclosing;
        if let Ok(mut ty) = aliased {
            if params.is_empty() {
                let own = self.intern_name(&name);
                ty = self.ctx.krate.types.close_recursion(own, ty);
                if self.ctx.krate.types.recursive_alias(ty) == Some(own) {
                    self.declare_recursive_alias(own, ty, self.span(stmt.range()));
                }
            }
            let mut texts = self.stated_texts(value);
            if let Some(union) = &mut texts.own {
                union.name.get_or_insert_with(|| name.clone());
            }
            // A second name for a class constructs it too, here and for an importer.
            let named = expr_simple_name(value).and_then(|class| self.items.get(class).copied());
            if let Some(item) = named.filter(|item| matches!(self.item_ref(*item), Item::Class(_))) {
                self.items.insert(name.clone(), item);
                self.exports.insert(name.clone(), item);
            }
            if let Some(chain) = expr_simple_name(value).and_then(|class| self.exception_class_chain(class)) {
                self.exception_classes.insert(name.clone(), chain);
            }
            self.type_aliases.insert(name, TypeAliasDef { ty, params, texts });
        }
        true
    }

    /// Declares the alias `name` of the type `ty` that names itself, once: a stub spells the
    /// type by this name.
    fn declare_recursive_alias(&mut self, name: Symbol, ty: TypeId, span: Span) {
        let is_declared = |item: &Item| matches!(item, Item::TypeAlias(alias) if alias.name == name && alias.ty == ty);
        if self.ctx.krate.items.iter().any(is_declared) {
            return;
        }
        let item = self.ctx.krate.push_item(Item::TypeAlias(smelt_hir::TypeAlias {
            name,
            type_params: Vec::new(),
            ty,
            span,
            decode_facts: None,
        }));
        self.pending_module_items.push(item);
    }

    /// Collect the type-parameter names an alias's right-hand side mentions, in
    /// first-appearance order.
    ///
    /// Pre-PEP-695 Python does not declare an alias's parameters; they are
    /// simply whichever `TypeVar`s appear in the aliased expression, and a
    /// subscripted use supplies them left to right. Walking the source
    /// expression (rather than the lowered type) keeps that order exact.
    fn collect_alias_params(&self, value: &Expr, params: &mut Vec<String>) {
        match value {
            Expr::Name(name) => {
                let name = name.id.as_str();
                if self.type_param_names.iter().any(|known| known == name)
                    && !params.iter().any(|seen| seen == name)
                {
                    params.push(name.to_owned());
                }
            }
            Expr::Subscript(subscript) => {
                self.collect_alias_params(&subscript.value, params);
                self.collect_alias_params(&subscript.slice, params);
            }
            Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. })
            // A callable's parameter list (`Callable[[A, B], R]`).
            | Expr::List(ruff_python_ast::ExprList { elts, .. }) => {
                for element in elts {
                    self.collect_alias_params(element, params);
                }
            }
            Expr::Starred(starred) => self.collect_alias_params(&starred.value, params),
            // A quoted annotation names what its text does.
            Expr::StringLiteral(text) => {
                if let Ok(parsed) = ruff_python_parser::parse_expression(text.value.to_str()) {
                    self.collect_alias_params(&parsed.into_syntax().body, params);
                }
            }
            Expr::BinOp(binary) => {
                self.collect_alias_params(&binary.left, params);
                self.collect_alias_params(&binary.right, params);
            }
            _ => {}
        }
    }

    /// Resolve a subscripted type alias (`Result[int, str]`) by substituting the
    /// supplied arguments for the alias's parameters.
    ///
    /// Returns `None` when the base name is not an alias, so the ordinary
    /// generic handling still runs. A use that supplies the wrong number of
    /// arguments substitutes what it can and leaves the rest as declared, which
    /// keeps the alias usable while `ty` reports the arity error at the source.
    fn alias_subscript_annotation(
        &mut self,
        sub: &ruff_python_ast::ExprSubscript,
    ) -> Result<Option<TypeId>, SmeltError> {
        let Some(name) = expr_type_name(&sub.value) else {
            return Ok(None);
        };
        self.declare_callable_protocol(name);
        let Some(alias) = self.type_aliases.get(name).cloned() else {
            return Ok(None);
        };
        let arg_exprs: Vec<&Expr> = match sub.slice.as_ref() {
            Expr::Tuple(tuple) => tuple.elts.iter().collect(),
            single => vec![single],
        };
        let mut instantiation = Instantiation::new(alias.params.clone());
        for (param, arg) in alias.params.iter().zip(arg_exprs) {
            let arg_ty = self.annotation_to_hir(arg)?;
            instantiation.bound.insert(*param, arg_ty);
        }
        let ty = self.instantiate_alias(&alias, instantiation.clone());
        self.describe_callable(name, ty, &instantiation);
        Ok(Some(ty))
    }

    /// The type `alias` names at one use of it. A parameter the use does not
    /// supply (`Pred` for `Pred[T]`) is an unknown type to Python, and stays
    /// the unresolved name an annotation the module does not define lowers to:
    /// it must not become a parameter of the function being annotated, even
    /// one of the same name.
    fn instantiate_alias(&mut self, alias: &TypeAliasDef, mut instantiation: Instantiation) -> TypeId {
        for param in &alias.params {
            let unresolved = self.intern_type(Type::Class { name: *param, args: Vec::new() });
            instantiation.bound.entry(*param).or_insert(unresolved);
        }
        self.instantiate(alias.ty, &instantiation)
    }

    /// The type named `name` at `range` with the classes beside it whose instances
    /// the slot keeps (`kept_members.rs`); `None` for one that keeps nothing.
    fn kept_annotation(&mut self, name: &str, range: TextRange) -> Result<Option<TypeId>, SmeltError> {
        let beside = self.program_classes.kept_members.beside(&self.path, range).to_vec();
        let (own, made_of) = match name {
            "str" => (Type::PyStr, "str"),
            "float" => (Type::Float, "int"),
            _ => return Ok(None),
        };
        let mut types = Vec::new();
        // The names in a quoted type are all at its place.
        for class in beside {
            if self.program_classes.kept_members.base(&class) == Some(made_of) {
                types.extend(self.kept_class(&class));
            }
        }
        if types.is_empty() {
            return Ok(None);
        }
        types.insert(0, self.intern_type(own));
        self.union_from_types(types, self.span(range)).map(Some)
    }

    /// The type of the instances of `class`, an `Enum` class or `int`, where this
    /// module knows it: the module that uses it lowers after the one that declares it.
    fn kept_class(&mut self, class: &str) -> Option<TypeId> {
        if class == "int" {
            return Some(self.intern_type(Type::PyInt));
        }
        if !self.ctx.enum_classes.contains_key(class) && !self.program_classes.kept_members.declares(&self.path, class) {
            return None;
        }
        let name = self.intern_name(class);
        Some(self.intern_type(Type::Class { name, args: Vec::new() }))
    }

    /// The type of the variable that `target` first stores a value of type `given`
    /// in: with the classes beside it whose instances it keeps.
    fn kept_binding(&mut self, target: TextRange, given: TypeId) -> Result<TypeId, SmeltError> {
        let beside = self.program_classes.kept_members.beside(&self.path, target).to_vec();
        if beside.is_empty() { Ok(given) } else { self.kept_type(given, &beside, self.span(target)) }
    }

    /// `ty` with the instances of the classes `beside` kept in each `str` and `float` of
    /// it, also in the items of a container.
    fn kept_type(&mut self, ty: TypeId, beside: &[String], span: Span) -> Result<TypeId, SmeltError> {
        if let Some((name, opened)) = self.ctx.krate.types.opened_union(ty) {
            let kept = self.kept_type(opened, beside, span)?;
            return Ok(if kept == opened { ty } else { self.ctx.krate.types.closed_at(name, kept) });
        }
        let Some(shape) = self.ctx.krate.types.get(ty).cloned() else { return Ok(ty) };
        if matches!(shape, Type::List(_) | Type::Set(_) | Type::Dict(..) | Type::Tuple(_) | Type::Generator { .. }) {
            let widened = shape.try_map_children(|item| self.kept_type(item, beside, span).ok());
            return Ok(widened.map_or(ty, |whole| self.intern_type(whole)));
        }
        let stored = self.union_like_members(&shape).unwrap_or_default();
        let mut types = Vec::new();
        for member in &stored {
            types.push(if self.contains_mutable_container(*member) { self.kept_type(*member, beside, span)? } else { *member });
        }
        if types == stored {
            types = vec![ty];
        }
        let [text, float, int] = [Type::PyStr, Type::Float, Type::PyInt].map(|scalar| self.intern_type(scalar));
        let holds = |scalar: TypeId| ty == scalar || stored.contains(&scalar);
        for class in beside {
            // An `int` holds the members of an `IntEnum`.
            let kept = match self.program_classes.kept_members.base(class) {
                Some("str") if holds(text) => self.kept_class(class),
                Some("int") if holds(float) => Some(int),
                _ => None,
            };
            types.extend(kept.filter(|kept| !holds(*kept)));
        }
        if types == [ty] { Ok(ty) } else { self.union_from_types(types, span) }
    }

    /// Lower a bare name in annotation position (e.g. `int`, `str`, `MyClass`).
    fn name_annotation(&mut self, name: &str, range: TextRange) -> Result<TypeId, SmeltError> {
        let span = self.span(range);
        if self.function_type_params.erased.iter().any(|param| param == name) {
            return Ok(self.python_value(smelt_hir::ErasureReason::EndlessInstances, span, name));
        }
        // A type parameter of the function being lowered.
        if self.function_type_params.names.iter().any(|param| param == name) {
            let symbol = self.intern_name(name);
            return Ok(self.intern_type(Type::TypeParam { name: symbol }));
        }
        // A module-level type alias resolves to the type it names.
        self.declare_callable_protocol(name);
        if let Some(alias) = self.type_aliases.get(name).cloned() {
            let bare = Instantiation::new(alias.params.clone());
            let ty = self.instantiate_alias(&alias, bare.clone());
            self.describe_callable(name, ty, &bare);
            return Ok(ty);
        }
        // Every builtin exception class shares one type (see
        // `py_exception_type`); a user exception class is an ordinary class.
        if self.exception_class_chain(name).is_some() && !self.exception_classes.contains_key(name) {
            return Ok(self.py_exception_type());
        }
        if let Some(kept) = self.kept_annotation(name, range)? {
            return Ok(kept);
        }
        match name {
            "int" => Ok(self.intern_type(Type::PyInt)),
            "float" => Ok(self.intern_type(Type::Float)),
            "str" => Ok(self.intern_type(Type::PyStr)),
            // What `typing` calls a text built from literals alone: only a
            // checker tells it from any other.
            "LiteralString" if !self.items.contains_key(name) => Ok(self.intern_type(Type::PyStr)),
            "bool" => Ok(self.intern_type(Type::Bool)),
            "None" | "NoneType" => Ok(self.intern_type(Type::UNDEFINED)),
            NOT_IMPLEMENTED_TYPE => Ok(self.intern_type(Type::DECLINED)),
            "NotImplementedType" if !self.items.contains_key(name) => Ok(self.intern_type(Type::DECLINED)),
            "Never" | "NoReturn" if !self.items.contains_key(name) => Ok(self.intern_type(Type::Never)),
            // Any value at all. `object` says so; `Any` says nothing.
            "object" if !self.items.contains_key(name) => {
                Ok(self.python_value(smelt_hir::ErasureReason::SourceUnknown, span, name))
            }
            "Any" if !self.items.contains_key(name) => {
                Ok(self.python_value(smelt_hir::ErasureReason::ExplicitAny, span, name))
            }
            "range" if !self.program_binds_name(name) => Ok(self.range_type()),
            "TracebackType" if !self.items.contains_key(name) => Ok(self.py_traceback_type()),
            "Callable" if !self.items.contains_key(name) => Ok(self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, name)),
            // Without its arguments a container is one of any values.
            "list" | "List" | "dict" | "Dict" | "set" | "Set" | "frozenset" | "FrozenSet" | "tuple" | "Tuple" if !self.items.contains_key(name) => {
                let any = self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, name);
                Ok(match name {
                    "list" | "List" => self.intern_type(Type::List(any)),
                    "dict" | "Dict" => self.intern_type(Type::Dict(any, any)),
                    "set" | "Set" => self.intern_type(Type::Set(any)),
                    "frozenset" | "FrozenSet" => {
                        let members = self.intern_type(Type::Set(any));
                        self.frozen_set(members)
                    }
                    _ => self.any_length_tuple(any),
                })
            }
            // Bare generic names without args are an error.
            "Optional" | "Union" | "Callable" | "Awaitable" => {
                Err(SmeltError::unsupported(
                    span,
                    format!("'{name}' requires type arguments, e.g. {name}[T]"),
                ))
            }
            other => {
                // Unknown → assume a class type (will be resolved later).
                let class = self.class_spelled(other);
                let sym = self.intern_name(class.as_deref().unwrap_or(other));
                let args = self.unfilled_arguments(sym, span);
                Ok(self.intern_type(Type::Class { name: sym, args }))
            }
        }
    }

    /// Lower a subscript annotation: `list[T]`, `Optional[T]`, `dict[K, V]`, …
    fn subscript_annotation(
        &mut self,
        sub: &ruff_python_ast::ExprSubscript,
    ) -> Result<TypeId, SmeltError> {
        // `Result[int, str]` — a parameterised module-level alias.
        if let Some(aliased) = self.alias_subscript_annotation(sub)? {
            return Ok(aliased);
        }
        if let Some(container) = self.py_collection_annotation(sub)? {
            return Ok(container);
        }
        let span = self.span(sub.range);
        let type_name = expr_type_name(&sub.value).unwrap_or("");

        match type_name {
            "list" | "List" => {
                let item = self.annotation_to_hir(&sub.slice)?;
                Ok(self.intern_type(Type::List(item)))
            }
            "set" | "Set" => {
                let item = self.annotation_to_hir(&sub.slice)?;
                Ok(self.intern_type(Type::Set(item)))
            }
            "frozenset" | "FrozenSet" => {
                let item = self.annotation_to_hir(&sub.slice)?;
                let members = self.intern_type(Type::Set(item));
                Ok(self.frozen_set(members))
            }
            "dict" | "Dict" => {
                let (k, v) = two_type_args(&sub.slice, span)?;
                let key = self.annotation_to_hir(k)?;
                let val = self.annotation_to_hir(v)?;
                Ok(self.intern_type(Type::Dict(key, val)))
            }
            "tuple" | "Tuple" => {
                if let Expr::Tuple(parts) = sub.slice.as_ref()
                    && let [item, Expr::EllipsisLiteral(_)] = parts.elts.as_slice()
                {
                    let item_ty = self.annotation_to_hir(item)?;
                    return Ok(self.any_length_tuple(item_ty));
                }
                // `tuple[()]` is the empty tuple; otherwise lower each element.
                let items = if let Expr::Tuple(t) = sub.slice.as_ref() {
                    t.elts
                        .iter()
                        .map(|e| self.annotation_to_hir(e))
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    vec![self.annotation_to_hir(&sub.slice)?]
                };
                Ok(self.intern_type(Type::Tuple(items)))
            }
            "type" | "Type" if let Some(class) = self.exception_class_annotation(&sub.slice) => Ok(class),
            "Optional" => {
                let inner = self.annotation_to_hir(&sub.slice)?;
                Ok(smelt_hir::type_normalize::optional_of(
                    &mut self.ctx.krate.types,
                    inner,
                ))
            }
            "Union" => {
                let types = if let Expr::Tuple(t) = sub.slice.as_ref() {
                    t.elts
                        .iter()
                        .map(|e| self.annotation_to_hir(e))
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    return self.annotation_to_hir(&sub.slice);
                };
                self.union_from_types(types, span)
            }
            "Literal" => self.literal_annotation(&sub.slice, span),
            SYNTHESIZED_OMITTABLE => {
                let declared = self.annotation_to_hir(&sub.slice)?;
                Ok(if self.type_admits_none(declared) { declared } else { self.intern_type(Type::Optional(declared, smelt_hir::Absence::Undefined)) })
            }
            "Callable" | SYNTHESIZED_CALLABLE => {
                // `Callable[[P1, P2], R]`
                let (param_list_expr, return_expr) = two_type_args(&sub.slice, span)?;
                // `Callable[..., R]` is called with anything, and binds it when it runs.
                if param_list_expr.is_ellipsis_literal_expr() {
                    return Ok(self.python_value(smelt_hir::ErasureReason::ExplicitAny, span, type_name));
                }
                let params = if let Expr::List(l) = param_list_expr {
                    l.elts
                        .iter()
                        .map(|e| self.annotation_to_hir(e))
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    return Err(SmeltError::unsupported(
                        span,
                        "Callable first argument must be a list of param types, e.g. [int, str]",
                    ));
                };
                let return_ty = self.annotation_to_hir(return_expr)?;
                Ok(self.intern_type(Type::Function(FunctionType::new(params, return_ty))))
            }
            // A generator: its yield type, nothing sent in, nothing returned.
            "Iterator" | "Generator" => self.generator_annotation(sub, type_name, span),
            "Awaitable" | "Coroutine" | SYNTHESIZED_AWAITABLE => {
                let inner = self.annotation_to_hir(&sub.slice)?;
                Ok(self.intern_type(Type::Future(inner)))
            }
            _ => {
                // Generic class: `Foo[T, U]`, `Outer.Foo[T]`
                let nested = self.annotated_nested_class(&sub.value);
                let sym = self.intern_name(nested.as_deref().unwrap_or(type_name));
                let given = self.type_arguments(&sub.slice)?;
                let args = if given.len() < self.class_params(sym).len() { self.completed_arguments(sym, given, span) } else { given };
                Ok(self.intern_type(Type::Class { name: sym, args }))
            }
        }
    }

    /// The type arguments a subscript gives: `int, str` of `Pair[int, str]`.
    fn type_arguments(&mut self, slice: &Expr) -> Result<Vec<TypeId>, SmeltError> {
        match slice {
            Expr::Tuple(tuple) => tuple.elts.iter().map(|element| self.annotation_to_hir(element)).collect(),
            single => Ok(vec![self.annotation_to_hir(single)?]),
        }
    }

    /// Lower `Literal[v1, v2]` (PEP 586) to the type its values have: `str`
    /// for `Literal["r", "w"]`, a union for values of several types, the enum
    /// for `Literal[Color.RED]`. `ty` checked which values are allowed; the
    /// type holds any value of that type. Which declarations state a union of
    /// strings is noted beside them (`literal_texts.rs`).
    fn literal_annotation(&mut self, values: &Expr, span: Span) -> Result<TypeId, SmeltError> {
        let members = match values {
            Expr::Tuple(tuple) => tuple.elts.as_slice(),
            single => std::slice::from_ref(single),
        };
        let mut types = Vec::new();
        for member in members {
            let ty = match member {
                Expr::StringLiteral(_) => self.intern_type(Type::PyStr),
                Expr::BooleanLiteral(_) => self.intern_type(Type::Bool),
                // `Literal[-1]` is the other spelling of an `int`.
                Expr::NumberLiteral(_) | Expr::UnaryOp(_) => self.intern_type(Type::PyInt),
                Expr::BytesLiteral(bytes) => self.name_annotation("bytes", bytes.range)?,
                Expr::Attribute(enum_member) => self.annotation_to_hir(&enum_member.value)?,
                // `None`, or another `Literal[..]` or an alias of one.
                nested => self.annotation_to_hir(nested)?,
            };
            if !types.contains(&ty) {
                types.push(ty);
            }
        }
        self.union_from_types(types, span)
    }

    /// Lower a PEP 604 `T | U | V` expression to Optional or Union.
    fn bitor_annotation(&mut self, expr: &Expr) -> Result<TypeId, SmeltError> {
        let span = self.span(expr.range());
        let mut parts: Vec<&Expr> = Vec::new();
        collect_bitor_parts(expr, &mut parts);
        let types = parts
            .iter()
            .map(|p| self.annotation_to_hir(p))
            .collect::<Result<Vec<_>, _>>()?;
        self.union_from_types(types, span)
    }

    /// Apply Optional vs Union logic — mirrors `ts_type_to_hir`'s union branch.
    pub(super) fn union_from_types(
        &mut self,
        members: Vec<TypeId>,
        span: Span,
    ) -> Result<TypeId, SmeltError> {
        if let Some(answers) = self.without_declined(&members) {
            let answer = self.union_from_types(answers, span)?;
            return Ok(self.declining_type(answer));
        }
        let none_ty = self.intern_type(Type::UNDEFINED);
        // A member that can itself be `None` (`A | (B | None)`, as the branches
        // of `a if x else b if y else None` give) puts its `None` beside the
        // others: Python has one `None`, wherever it was written.
        let mut has_none = false;
        let mut types = Vec::with_capacity(members.len());
        for member in members {
            let (present, undefined, null) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, member);
            has_none |= undefined || null || present == none_ty;
            if present != none_ty && !types.contains(&present) {
                types.push(present);
            }
        }

        match (types.len(), has_none) {
            (0, _) => Ok(none_ty),
            (1, true) => {
                let [inner] = types.as_slice() else {
                    return Err(SmeltError::unsupported(
                        span,
                        "internal error: union normalization expected one non-None type",
                    ));
                };
                Ok(smelt_hir::type_normalize::optional_of(
                    &mut self.ctx.krate.types,
                    *inner,
                ))
            }
            (1, false) => {
                let [inner] = types.as_slice() else {
                    return Err(SmeltError::unsupported(
                        span,
                        "internal error: union normalization expected one non-None type",
                    ));
                };
                Ok(*inner)
            }
            // `A | B | None` is an optional of the union `A | B`: a Rust
            // `Option<SmeltUnionN>`, the shape a hand port writes, whose
            // members `isinstance` and `is None` can test. The canonical
            // union-with-a-`None`-arm has no concrete enum (codegen erases it,
            // `union_member_is_concrete`), which would put a value with a
            // fully static shape behind `SmeltUnknown`.
            (_, true) => {
                let raw_union = self.intern_type(Type::Union(types));
                let union = smelt_hir::type_normalize::normalize_type(
                    &mut self.ctx.krate.types,
                    raw_union,
                    smelt_hir::type_normalize::NormalizeOptions::default(),
                );
                Ok(smelt_hir::type_normalize::optional_of(&mut self.ctx.krate.types, union))
            }
            (_, false) => {
                let union = self.intern_type(Type::Union(types));
                Ok(smelt_hir::type_normalize::normalize_type(
                    &mut self.ctx.krate.types,
                    union,
                    smelt_hir::type_normalize::NormalizeOptions::default(),
                ))
            }
        }
    }

}

/// Whether `ty` is the `int` primitive, for the numeric-tower widening rule in
/// [`ModuleBuilder::type_assignable_to`].
fn is_int_like(ty: &Type) -> bool {
    matches!(ty, Type::PyInt)
}

/// Whether `ty` is the `float` primitive, for the numeric-tower widening rule in
/// [`ModuleBuilder::type_assignable_to`] (an `int` value satisfies a `float`
/// contract in Python).
fn is_float_like(ty: &Type) -> bool {
    matches!(ty, Type::Float)
}

/// `expr`, parsed from the text of a string annotation, with every node's
/// range set to the string literal's `range`, so a diagnostic about the
/// annotation points at the string in the source file.
fn relocated_annotation(mut expr: Expr, range: TextRange) -> Expr {
    ruff_python_ast::relocate::relocate_expr(&mut expr, range);
    expr
}

/// `spelling` with each parameter list that `ty` spells for a `ParamSpec`
/// (`Counted[(a: int, /, b: str = "x"), bool]`) as the list an annotation
/// writes. `None` when it has none, or one that a list cannot say.
fn with_parameter_lists_written(spelling: &str) -> Option<String> {
    let mut written = String::with_capacity(spelling.len());
    let mut rest = spelling;
    let mut is_changed = false;
    while let Some((before, after)) = rest.split_once('(') {
        let end = closing_bracket(after)?;
        let (listed, remaining) = (after.get(..end)?, after.get(end..)?.strip_prefix(')')?);
        // `(int, /) -> str` is a callable, and `(A | B)` a group.
        let is_argument = before.trim_end().ends_with(['[', ',']) && !remaining.trim_start().starts_with("->");
        if !is_argument {
            return None;
        }
        let params = split_at_commas(listed).into_iter().filter(|param| *param != "/").map(written_parameter).collect::<Option<Vec<_>>>()?;
        written.push_str(before);
        written.push('[');
        written.push_str(&params.join(", "));
        written.push(']');
        rest = remaining;
        is_changed = true;
    }
    written.push_str(rest);
    is_changed.then_some(written)
}

/// `spelling` with each `(int, /) -> str`, as `ty` spells a `Callable[[int], str]`,
/// written as one. `None` for a function whose parameters have names, as a call
/// of it may pass one by name, which no annotation says.
fn with_callables_written(spelling: &str) -> Option<String> {
    if !spelling.contains("->") {
        return Some(spelling.to_owned());
    }
    let group = spelling.strip_prefix('(').and_then(|after| {
        let end = closing_bracket(after)?;
        Some((after.get(..end)?, after.get(end..)?.strip_prefix(')')?))
    });
    match group {
        Some((inside, "")) => with_callables_written(inside),
        Some((inside, rest)) if rest.starts_with(" -> ") => {
            if inside == "..." {
                let returned = with_callables_written(rest.strip_prefix(" -> ")?)?;
                return Some(format!("{SYNTHESIZED_CALLABLE}[..., {returned}]"));
            }
            let mut takes = split_at_commas(inside);
            if takes.pop_if(|last| *last == "/").is_none() && !takes.is_empty() {
                return None;
            }
            let params = takes.into_iter().map(with_callables_written).collect::<Option<Vec<_>>>()?;
            let returned = with_callables_written(rest.strip_prefix(" -> ")?)?;
            Some(format!("{SYNTHESIZED_CALLABLE}[[{}], {returned}]", params.join(", ")))
        }
        _ => {
            let arms = split_outside_brackets(spelling, '|');
            let written = (arms.len() > 1).then(|| arms.into_iter().map(with_callables_written).collect::<Option<Vec<_>>>())??;
            Some(written.join(" | "))
        }
    }
}

/// The names in the parameter list among the type arguments of `spelling`, an
/// instance generic over a `ParamSpec`. `None` when one has no name.
fn spelled_parameter_names(spelling: &str) -> Option<Vec<String>> {
    let (_, after) = spelling.split_once('[')?;
    let arguments = split_at_commas(after.get(..closing_bracket(after)?)?);
    let listed = arguments.iter().find_map(|argument| argument.strip_prefix('(')?.strip_suffix(')'))?;
    let params = split_at_commas(listed);
    let is_plain = params.iter().all(|param| !param.starts_with('*') && *param != "/");
    let names = params.iter().map(|param| Some(param.split_once(": ")?.0.to_owned())).collect::<Option<Vec<_>>>();
    names.filter(|_| is_plain)
}

/// The type of the parameter that `ty` spells as `param`. `None` for one
/// passed by name only, and for `*args` and `**kwargs`.
fn written_parameter(param: &str) -> Option<String> {
    if param.starts_with('*') {
        return None;
    }
    let named = param.split_once(": ").filter(|(name, _)| name.chars().all(|letter| letter == '_' || letter.is_alphanumeric()));
    let typed = named.map_or(param, |(_, ty)| ty);
    if typed.contains('(') {
        return None;
    }
    Some(typed.split_once(" = ").map_or_else(|| typed.to_owned(), |(ty, _)| format!("{SYNTHESIZED_OMITTABLE}[{ty}]")))
}

/// Where the bracket that `text` starts inside of closes.
fn closing_bracket(text: &str) -> Option<usize> {
    let mut depth = 0_u32;
    for (index, letter) in text.char_indices() {
        match letter {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' if depth == 0 => return Some(index),
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// The parts of `text` between its commas, those inside brackets aside.
fn split_at_commas(text: &str) -> Vec<&str> {
    split_outside_brackets(text, ',')
}

/// The parts of `text` between each `separator` that is not inside brackets.
fn split_outside_brackets(text: &str, separator: char) -> Vec<&str> {
    let mut depth = 0_i32;
    let parts = text.split(|letter| {
        match letter {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        letter == separator && depth == 0_i32
    });
    parts.map(str::trim).filter(|part| !part.is_empty()).collect()
}
