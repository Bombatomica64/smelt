// Functions made concrete for the types of the arguments they are called with.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Some annotations accept values of types that share no Rust type: a
// `Sequence[int]` is a list or a tuple, an `N: float` an `int` or a `float`, an
// `A: Named` any class with a `nm` method. A person porting such a function
// writes it once per type it is used with, and so does this lowering:
//
//     def total(xs: Iterable[int]) -> int: ...
//     total([1, 2]); total((3, 4)); total({5: "a"})
//
// calls the function itself with the list, which is the container an abstract
// collection stands for where nothing says otherwise (`list`, `dict` or `set`),
// and a copy of it for the tuple and for the dict. In the copy the parameter
// has the type of the argument, and so has a type parameter it speaks about.
//
// A type parameter with a bound or constraints, or one that a `type[T]`
// parameter names, is always the type of the call: the function's body uses
// what only the concrete type has.

/// Whether `expr` is `[]` or `{}`, whose items are of any type.
fn is_empty_display(expr: &Expr) -> bool {
    match expr {
        Expr::List(list) => list.elts.is_empty(),
        Expr::Dict(dict) => dict.items.is_empty(),
        _ => false,
    }
}

/// The container an abstract collection annotation stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AbstractCollection {
    /// A `list`.
    Items,
    /// A `set`.
    Members,
    /// A `dict`.
    Mapping,
    /// None: the annotation says nothing about the items, nor what the value is.
    /// It is any value (`object`) where no call says.
    Opaque,
}

impl AbstractCollection {
    /// The collection the class `path` of the standard library is.
    fn from_qualified(path: &str) -> Option<Self> {
        let name = path.strip_prefix("collections.abc.").or_else(|| path.strip_prefix("typing."))?;
        Some(match name {
            "Sequence" | "MutableSequence" | "Collection" | "Iterable" | "Container" | "Reversible" => Self::Items,
            "AbstractSet" | "MutableSet" => Self::Members,
            "Set" if path.starts_with("collections.") => Self::Members,
            "Mapping" | "MutableMapping" => Self::Mapping,
            "Sized" | "Hashable" => Self::Opaque,
            _ => return None,
        })
    }
}

/// What an expression is lowered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoweringPurpose {
    /// The program, which evaluates it.
    Program,
    /// Its type alone: it is lowered again where it is evaluated.
    Type,
}

/// A parameter and the argument a call gives it.
struct GivenArgument {
    /// The parameter.
    name: String,
    /// Its annotation.
    annotation: Expr,
    /// Its type, over the function's own type parameters. `None` for one that
    /// no type is written for (`Sized`, `type[T]`).
    declared: Option<TypeId>,
    /// The argument.
    value: Expr,
    /// Whether it is one of the rest that `*args` takes.
    is_rest: bool,
}

/// Whether `annotation` is `type[..]`.
fn is_class_annotation(annotation: &Expr) -> bool {
    matches!(annotation, Expr::Subscript(subscript) if matches!(expr_type_name(&subscript.value), Some("type" | "Type")))
}

/// The arguments of `call` beside the parameters of `function` that take them.
/// `None` when an unpacked argument hides which takes what.
fn given_arguments(function: &StmtFunctionDef, call: &ruff_python_ast::ExprCall) -> Option<Vec<GivenArgument>> {
    arguments_for(function, call, |parameter, value, is_rest| {
        parameter.annotation.as_deref().map(|annotation| GivenArgument { name: parameter.name.to_string(), annotation: annotation.clone(), declared: None, value: value.clone(), is_rest })
    })
}

/// Match supplied arguments to their positional or named parameters before
/// deciding which ones contribute type information.
fn arguments_for<T>(
    function: &StmtFunctionDef,
    call: &ruff_python_ast::ExprCall,
    mut taken: impl FnMut(&ruff_python_ast::Parameter, &Expr, bool) -> Option<T>,
) -> Option<Vec<T>> {
    if call.arguments.args.iter().any(Expr::is_starred_expr) || call.arguments.keywords.iter().any(|keyword| keyword.arg.is_none()) {
        return None;
    }
    let mut positional = function.parameters.posonlyargs.iter().chain(&function.parameters.args);
    let mut given = Vec::new();
    for value in &call.arguments.args {
        let parameter = positional.next().map(|param| (&param.parameter, false)).or_else(|| function.parameters.vararg.as_deref().map(|rest| (rest, true)));
        given.extend(parameter.and_then(|(found, is_rest)| taken(found, value, is_rest)));
    }
    for keyword in &call.arguments.keywords {
        let parameter = keyword.arg.as_ref().and_then(|name| function.parameters.find(name.as_str()));
        given.extend(parameter.and_then(|found| taken(&found.parameter, &keyword.value, false)));
    }
    Some(given)
}

impl ModuleBuilder<'_> {
    /// The path of what `annotation` names in the standard library.
    fn standard_path(&self, annotation: &Expr) -> Option<String> {
        match annotation {
            Expr::Name(name) => self.qualified_import_path(name.id.as_str(), &[]),
            Expr::Attribute(attribute) => self.qualified_attribute(attribute),
            _ => None,
        }
    }

    /// The abstract collection that `annotation` names, without its arguments.
    fn abstract_collection_of(&self, annotation: &Expr) -> Option<AbstractCollection> {
        AbstractCollection::from_qualified(&self.standard_path(annotation)?)
    }

    /// The container that `Sequence[int]` or another abstract collection stands
    /// for. `None` when `annotation` is not one.
    fn abstract_collection_annotation(&mut self, annotation: &Expr) -> Result<Option<TypeId>, SmeltError> {
        let (named, arguments) = match annotation {
            Expr::Subscript(subscript) => (subscript.value.as_ref(), Some(subscript.slice.as_ref())),
            bare => (bare, None),
        };
        let Some(collection) = self.abstract_collection_of(named) else {
            return Ok(None);
        };
        if collection == AbstractCollection::Opaque {
            return Ok(Some(self.intern_type(Type::PyValue)));
        }
        let span = self.span(annotation.range());
        // Without its arguments it is one of any values.
        let any = self.intern_type(Type::PyValue);
        let mut item = |items: Option<&Expr>| items.map_or(Ok(any), |written| self.annotation_to_hir(written));
        let container = match collection {
            AbstractCollection::Mapping => match arguments.map(|both| two_type_args(both, span)).transpose()? {
                Some((key, value)) => Type::Dict(item(Some(key))?, item(Some(value))?),
                None => Type::Dict(any, any),
            },
            AbstractCollection::Members => Type::Set(item(arguments)?),
            AbstractCollection::Items | AbstractCollection::Opaque => Type::List(item(arguments)?),
        };
        let ty = self.intern_type(container);
        self.abstract_containers.insert(ty);
        Ok(Some(ty))
    }

    /// The type of a variable annotated `annotation`, which lowers to
    /// `declared`, that only ever holds one value of type `given`: a
    /// `names: Sequence[str] = ("a", "b")` is the tuple.
    fn open_variable_type(&mut self, annotation: &Expr, declared: TypeId, given: TypeId) -> TypeId {
        if self.is_open_annotation(annotation) { self.slot_for(declared, given).unwrap_or(declared) } else { declared }
    }

    /// The value of a variable annotated `annotation`, which lowers to
    /// `declared`.
    fn open_variable_value(&mut self, (annotation, declared): (&Expr, TypeId), written: &Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let Expr::Tuple(_) = written else {
            return self.expression_with_hint(written, body, Some(declared));
        };
        let hint = (!self.is_open_annotation(annotation)).then_some(declared);
        self.expression_with_hint(written, body, hint)
    }

    /// Whether a method takes `arg` for `slot`, an abstract collection that
    /// stands for a list, though `arg` may be another container: the method has
    /// no copy for it, and the code generator makes the list.
    fn takes_other_containers(&self, arg: &Expr, slot: TypeId) -> bool {
        let is_list = matches!(arg, Expr::List(_) | Expr::ListComp(_));
        !is_list && self.abstract_containers.contains(&slot) && matches!(self.ctx.krate.types.get(slot), Some(Type::List(_)))
    }

    /// Refuse a value of the container type `given` where an abstract
    /// collection stands for another container, as `slot` does: it would be
    /// copied into that one, and print as it.
    fn require_container(&mut self, given: TypeId, slot: TypeId, span: Span) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let is_other = match (types.get(slot), types.get(given)) {
            (Some(Type::List(_)), Some(kind)) => matches!(kind, Type::Set(_) | Type::Dict(..) | Type::Tuple(_) | Type::PyStr | Type::Generator { .. }),
            (Some(Type::Set(_)), Some(kind)) => matches!(kind, Type::List(_)),
            (Some(Type::Tuple(slots)), Some(Type::Tuple(items))) => slots.len() != items.len(),
            _ => false,
        };
        if is_other && self.abstract_containers.contains(&slot) {
            self.refused_container = Some(given);
            return Err(SmeltError::unsupported(span, "an abstract collection is a `list`, `dict` or `set` here: only a function called by name takes another container for one"));
        }
        Ok(())
    }

    /// Refuse an operator on a value of a type parameter's type, which only a
    /// copy of the function for one type can compute.
    fn require_known_operands(&self, operands: [smelt_hir::ExprId; 2], span: Span, body: &Body) -> Result<(), SmeltError> {
        let open = operands.into_iter().find_map(|operand| match self.ctx.krate.types.get(Self::expr_ty(body, operand)) {
            Some(Type::TypeParam { name }) => self.ctx.krate.symbols.get(*name),
            _ => None,
        });
        open.map_or(Ok(()), |name| Err(SmeltError::unsupported(span, format!("this operator needs a concrete type for the type parameter `{name}`"))))
    }

    /// `function`, a copy whose parameters have the types of a call's
    /// arguments, without the branches of its `isinstance` tests that a value
    /// of that type never takes.
    fn settle_type_tests(&mut self, function: &mut StmtFunctionDef) {
        let names = function.parameters.iter().map(|param| param.name().to_string()).collect::<Vec<_>>();
        let single = Self::single_binding_names(&names.iter().map(String::as_str).collect::<Vec<_>>(), &function.body);
        let mut known = HashMap::new();
        for param in function.parameters.iter().filter(|param| single.contains(param.name().as_str())) {
            if let Some(ty) = param.annotation().and_then(|annotation| self.annotation_to_hir(annotation).ok()) {
                known.insert(param.name().to_string(), ty);
            }
        }
        self.settle_statements(&mut function.body, &known);
    }

    /// [`Self::settle_type_tests`] in `stmts`, where the locals `known` have
    /// the types they map to.
    fn settle_statements(&mut self, stmts: &mut ruff_python_ast::Suite, known: &HashMap<String, TypeId>) {
        let mut settled = Vec::new();
        for mut stmt in std::mem::take(stmts) {
            let taken = match &mut stmt {
                Stmt::If(branches) => self.settle_branches(branches, known),
                Stmt::For(inner) => {
                    let mut within = known.clone();
                    if let (Expr::Name(target), Expr::Name(items)) = (inner.target.as_ref(), inner.iter.as_ref())
                        && let Some(&ty) = known.get(items.id.as_str())
                        && let Ok(Some(item)) = self.iter_item_type(ty, self.span(inner.range))
                        && Self::single_binding_names(&[], std::slice::from_ref(&Stmt::For(inner.clone()))).contains(target.id.as_str())
                    {
                        within.insert(target.id.to_string(), item);
                    }
                    self.settle_statements(&mut inner.body, &within);
                    None
                }
                Stmt::While(inner) => {
                    self.settle_statements(&mut inner.body, known);
                    None
                }
                Stmt::With(inner) => {
                    self.settle_statements(&mut inner.body, known);
                    None
                }
                Stmt::Try(inner) => {
                    self.settle_statements(&mut inner.body, known);
                    None
                }
                _ => None,
            };
            if taken.is_none() {
                self.settle_conditionals(&mut stmt, known);
            }
            match taken {
                Some(body) => settled.extend(body),
                None => settled.push(stmt),
            }
            if Self::always_leaves(&settled) {
                break;
            }
        }
        stmts.extend(settled);
    }

    /// Take out of `branches` those a value of a known type never takes. The
    /// statements of the one it always takes, when none before it is left.
    fn settle_branches(&mut self, branches: &mut StmtIf, known: &HashMap<String, TypeId>) -> Option<Vec<Stmt>> {
        let first = ElifElseClause { range: branches.range, node_index: ruff_python_ast::AtomicNodeIndex::NONE, test: Some(*branches.test.clone()), body: std::mem::take(&mut branches.body) };
        let mut kept = Vec::new();
        for mut clause in std::iter::once(first).chain(std::mem::take(&mut branches.elif_else_clauses)) {
            let answer = clause.test.as_ref().map_or(Some(true), |test| self.settled_test(test, known));
            if answer == Some(false) {
                continue;
            }
            self.settle_statements(&mut clause.body, known);
            if answer == Some(true) {
                clause.test = None;
                kept.push(clause);
                break;
            }
            kept.push(clause);
        }
        let mut remaining = kept.into_iter();
        let Some(head) = remaining.next() else {
            return Some(Vec::new());
        };
        let Some(test) = head.test else {
            return Some(head.body.into_iter().collect());
        };
        *branches.test = test;
        branches.body = head.body;
        branches.elif_else_clauses = remaining.collect();
        None
    }

    /// Take out of the conditional expressions of `stmt` the side a value of a
    /// known type never takes.
    fn settle_conditionals(&self, stmt: &mut Stmt, known: &HashMap<String, TypeId>) {
        /// Replaces each by the side it takes.
        struct Settled<'s, 'm>(&'s ModuleBuilder<'m>, &'s HashMap<String, TypeId>);
        impl ruff_python_ast::visitor::transformer::Transformer for Settled<'_, '_> {
            fn visit_expr(&self, expr: &mut Expr) {
                if let Expr::If(conditional) = expr
                    && let Some(answer) = self.0.settled_test(&conditional.test, self.1)
                {
                    let side = if answer { &conditional.body } else { &conditional.orelse };
                    *expr = Expr::clone(side);
                    self.visit_expr(expr);
                    return;
                }
                ruff_python_ast::visitor::transformer::walk_expr(self, expr);
            }
        }
        ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&Settled(self, known), stmt);
    }

    /// What `test` answers for locals of the types `known`, when they decide.
    fn settled_test(&self, test: &Expr, known: &HashMap<String, TypeId>) -> Option<bool> {
        match test {
            Expr::UnaryOp(unary) if unary.op == ruff_python_ast::UnaryOp::Not => self.settled_test(&unary.operand, known).map(|answer| !answer),
            Expr::Compare(compare) => {
                let ([op @ (CmpOp::Is | CmpOp::IsNot)], [Expr::Name(value), Expr::NoneLiteral(_)]) = (compare.ops.as_ref(), compare.operands.as_ref()) else {
                    return None;
                };
                self.is_always_none(*known.get(value.id.as_str())?).map(|is_none| is_none == (*op == CmpOp::Is))
            }
            Expr::Call(call) if expr_simple_name(&call.func) == Some("isinstance") && !self.program_binds_name("isinstance") => {
                let [Expr::Name(value), class] = call.arguments.args.as_ref() else {
                    return None;
                };
                self.is_always_instance(*known.get(value.id.as_str())?, class)
            }
            _ => None,
        }
    }

    /// Whether every value of type `ty` is `None`, or none is.
    fn is_always_none(&self, ty: TypeId) -> Option<bool> {
        match self.ctx.krate.types.get(ty)? {
            Type::PyInt | Type::Bool | Type::Float | Type::PyStr | Type::List(_) | Type::Dict(..) | Type::Set(_) | Type::Tuple(_) | Type::Class { .. } | Type::Function(_) => Some(false),
            known if *known == Type::UNDEFINED => Some(true),
            _ => None,
        }
    }

    /// Whether every value of type `ty` is an instance of `class`, or none is.
    /// `None` when that depends on the value.
    fn is_always_instance(&self, ty: TypeId, class: &Expr) -> Option<bool> {
        if let Expr::Tuple(classes) = class {
            let answers = classes.elts.iter().map(|one| self.is_always_instance(ty, one)).collect::<Vec<_>>();
            if answers.contains(&Some(true)) {
                return Some(true);
            }
            return answers.iter().all(|answer| *answer == Some(false)).then_some(false);
        }
        let name = expr_simple_name(class).filter(|name| !self.program_binds_name(name) && matches!(*name, "int" | "bool" | "float" | "str" | "list" | "dict" | "set" | "frozenset" | "tuple"))?;
        let own: &[&str] = match self.ctx.krate.types.get(ty)? {
            // An `int` may hold a `bool`.
            Type::PyInt if name == "bool" => return None,
            Type::PyInt => &["int"],
            Type::Bool => &["int", "bool"],
            // A `float` slot may be given an `int`.
            Type::Float if name == "int" || name == "bool" => return None,
            Type::Float => &["float"],
            Type::PyStr => &["str"],
            Type::List(_) => &["list"],
            Type::Dict(..) => &["dict"],
            Type::Set(_) => &["set"],
            Type::Tuple(_) => &["tuple"],
            Type::Class { .. } if self.any_length_item(ty).is_some() => &["tuple"],
            Type::Class { .. } if self.frozen_members(ty).is_some() => &["frozenset"],
            Type::Function(_) => &[],
            _ => return None,
        };
        Some(own.contains(&name))
    }

    /// The abstract collection that `annotation` is, with its arguments.
    fn abstract_collection_annotation_name(&self, annotation: &Expr) -> Option<AbstractCollection> {
        match annotation {
            Expr::Subscript(subscript) => self.abstract_collection_of(&subscript.value),
            _ => None,
        }
    }

    /// Whether `annotation` says of the value, or of a part of it, only what a
    /// call can: `Sized`, `list[Hashable]`, a `Sequence` without its items.
    fn is_opaque(&self, annotation: &Expr) -> bool {
        let applied = std::cell::RefCell::new(Vec::new());
        ruff_python_ast::helpers::any_over_expr(annotation, |part| {
            if let Expr::Subscript(subscript) = part {
                applied.borrow_mut().push(subscript.value.range());
            }
            self.abstract_collection_of(part).is_some_and(|collection| collection == AbstractCollection::Opaque || !applied.borrow().contains(&part.range()))
        })
    }

    /// Whether `annotation` accepts values of several Rust types: it names an
    /// abstract collection, or a generic class, whose argument may be a
    /// subclass of the one written.
    fn is_open_annotation(&self, annotation: &Expr) -> bool {
        ruff_python_ast::helpers::any_over_expr(annotation, |part| {
            self.abstract_collection_of(part).is_some()
                || matches!(part, Expr::Subscript(subscript) if expr_type_name(&subscript.value).is_some_and(|name| self.is_generic_class(name)))
        })
    }

    /// Whether `name` is a generic class of the program.
    fn is_generic_class(&self, name: &str) -> bool {
        self.items.get(name).is_some_and(|item| matches!(self.item_ref(*item), Item::Class(class) if !self.class_params(class.name).is_empty()))
            || self.program_classes.modules.borrow().iter().any(|written| written.generic_classes.contains(name))
    }

    /// The type parameters of `function` that are always the type of the call:
    /// those with a bound or constraints, and those a `type[T]` names.
    fn fixed_type_params(&self, function: &StmtFunctionDef) -> Vec<(String, TypeParamFacts)> {
        let is_concrete = self.concrete_forms.contains(function.name.as_str());
        let names = self.function_type_param_names(function);
        let facts = self.type_param_facts(&names, function.type_params.as_deref());
        let classes = function.parameters.iter().filter_map(|param| param.annotation()).filter(|annotation| is_class_annotation(annotation)).collect::<Vec<_>>();
        names
            .into_iter()
            .zip(facts)
            .filter(|(name, known)| is_concrete || known.bound.is_some() || !known.constraints.is_empty() || classes.iter().any(|annotation| mentions_one_of(annotation, [name.as_str()])))
            .collect()
    }

    /// Whether a call of `function` may ask for a copy of it that does not
    /// depend on a `ParamSpec`: its own body need not lower then.
    fn is_open_function(&self, function: &StmtFunctionDef) -> bool {
        function.parameters.iter_non_variadic_params().any(|param| param.annotation().is_none())
            || (function.returns.is_none() && !function.is_async && is_generator_function(function))
            || !self.fixed_type_params(function).is_empty()
            || function.parameters.iter().filter_map(|param| param.annotation()).any(|annotation| self.is_open_annotation(annotation) || is_class_annotation(annotation))
    }

    /// `call` of a function whose parameters accept several Rust types, as the
    /// call of its copy for the types given here. `None` when the function
    /// itself takes them.
    fn call_by_argument_types(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<ruff_python_ast::ExprCall>, SmeltError> {
        if let Some(function) = self.called_function(call).filter(|function| self.is_open_function(function)) {
            return self.call_of_copy(&function, call, body);
        }
        match self.called_method(call, body) {
            Some((method, direct)) => self.call_of_copy(&method, &direct, body),
            None => Ok(None),
        }
    }

    /// `call` of `function` as the call of its copy for the types given here,
    /// when it asks for one.
    fn call_of_copy(&mut self, function: &StmtFunctionDef, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<ruff_python_ast::ExprCall>, SmeltError> {
        let Some(mut given) = given_arguments(function, call) else {
            return Ok(None);
        };
        let fixed = self.fixed_type_params(function);
        let params = self.function_type_param_names(function);
        self.lower_queued_body(function.name.as_str());
        let runs_per_call = self.needs_copies(function.name.as_str());
        self.with_type_params(params.clone(), |this| {
            for argument in &mut given {
                let is_told_by_call = is_class_annotation(&argument.annotation) || this.is_opaque(&argument.annotation);
                argument.declared = this.annotation_to_hir(&argument.annotation).ok().filter(|_| !is_told_by_call);
            }
        });
        let mut solution = CallSolution::default();
        // Missing annotations have no declared slot to refine. Give the
        // existing instance cache the actual type, just as for opaque slots.
        if runs_per_call {
            let inferred = arguments_for(function, call, |parameter, value, rest| {
                if rest || parameter.annotation.is_some() {
                    return None;
                }
                let ty = self.supplied_type(value, None, body)?;
                Some((parameter.name.to_string(), ty))
            });
            solution.slots.extend(inferred.into_iter().flatten());
        }
        let mut open = fixed.iter().map(|(name, _)| name.clone()).collect::<std::collections::BTreeSet<_>>();
        let mut evidence = Instantiation::new(params.iter().map(|name| self.intern_name(name)).collect());
        for argument in &given {
            if is_class_annotation(&argument.annotation) {
                self.solve_class(argument, function, (&mut solution, &mut evidence));
            } else if self.is_open_annotation(&argument.annotation) || argument.declared.is_none() {
                self.solve_slot(argument, &params, (&mut solution, &mut open), body);
            }
        }
        for argument in given.iter().filter(|argument| mentions_one_of(&argument.annotation, open.iter().map(String::as_str))) {
            let known = solution.slots.get(&argument.name).copied();
            let supplied = if known.is_some() { known } else { self.argument_type(argument, body) };
            if let (Some(declared), Some(ty)) = (argument.declared, supplied) {
                let span = self.span(argument.value.range());
                self.collect_open_evidence((declared, ty), span, &mut evidence);
            }
        }
        self.solve_type_evidence(&mut evidence);
        for name in open {
            let facts = fixed.iter().find(|(param, _)| *param == name).map(|(_, facts)| facts);
            let symbol = self.intern_name(&name);
            let found = evidence.binding(symbol);
            // A parameter made concrete says the type it is given.
            let is_in_slot = given.iter().any(|argument| solution.slots.contains_key(&argument.name) && mentions_one_of(&argument.annotation, [name.as_str()]));
            if !runs_per_call && !is_in_slot && facts.is_some_and(|known| self.keeps_its_bound(known, found)) {
                continue;
            }
            if let Some(ty) = self.solved_type(found, facts)? {
                solution.types.insert(name, ty);
            }
        }
        let needs_copy = solution != CallSolution::default() || runs_per_call;
        if !needs_copy || self.names_own_params(&solution) {
            self.record_uncopied_call(function.name.as_str());
            return Ok(None);
        }
        let name = self.function_instance(function, &solution)?;
        let mut rewritten = call.clone();
        rewritten.func = Box::new(name_expr(&name, call.func.range()));
        let dropped = |param: Option<&str>| param.is_some_and(|known| solution.classes.contains_key(known));
        let mut positional = function.parameters.posonlyargs.iter().chain(&function.parameters.args);
        rewritten.arguments.args = call.arguments.args.iter().filter(|_| !dropped(positional.next().map(|param| param.name().as_str()))).cloned().collect();
        rewritten.arguments.keywords = call.arguments.keywords.iter().filter(|keyword| !dropped(keyword.arg.as_ref().map(ruff_python_ast::Identifier::as_str))).cloned().collect();
        Ok(Some(rewritten))
    }

    /// Whether `name` runs only as its copies: it does not lower on its own, or it
    /// hands its own type parameters to a function that does not.
    fn needs_copies(&self, name: &str) -> bool {
        let mut seen = std::collections::BTreeSet::new();
        let mut pending = vec![name];
        while let Some(called) = pending.pop() {
            if self.runs_per_call(called).is_some() {
                return true;
            }
            if seen.insert(called) {
                pending.extend(self.uncopied_calls.iter().filter(|(caller, _)| caller == called).map(|(_, callee)| callee.as_str()));
            }
        }
        false
    }

    /// The type that a type parameter with `facts` has where `found` was passed
    /// for it: one of its constraints, or its bound when nothing was.
    fn solved_type(&mut self, found: Option<TypeId>, facts: Option<&TypeParamFacts>) -> Result<Option<TypeId>, SmeltError> {
        let Some(known) = facts else {
            return Ok(found);
        };
        let constraints = known.constraints.iter().map(|constraint| self.annotation_to_hir(constraint)).collect::<Result<Vec<_>, _>>()?;
        // An `Any` given for a builtin type is read at it, as a parameter of
        // that type reads it.
        let given = found.filter(|ty| {
            let is_any = self.ctx.krate.types.get(*ty) == Some(&Type::PyValue);
            !is_any || !known.bound.as_ref().is_some_and(|bound| matches!(self.carried_bound(bound), Some(CarriedBound::Value(_))))
        });
        let Some(ty) = given else {
            return known.bound.as_ref().map(|bound| self.annotation_to_hir(bound)).transpose();
        };
        let chosen = constraints.iter().find(|constraint| **constraint == ty).or_else(|| constraints.iter().find(|constraint| self.is_kept_at(ty, **constraint)));
        Ok(Some(chosen.copied().unwrap_or(ty)))
    }

    /// Run `lower` with the type parameters `params` in scope.
    fn with_type_params<T>(&mut self, params: Vec<String>, lower: impl FnOnce(&mut Self) -> T) -> T {
        let enclosing = std::mem::replace(&mut self.function_type_params, params);
        let result = lower(self);
        self.function_type_params = enclosing;
        result
    }

    /// The name of the class that `value` is, `Item` or `lib.Item`. A class only
    /// its module names is known here by both names together.
    fn class_argument(&mut self, value: &Expr) -> Option<String> {
        if let Expr::Attribute(member) = value {
            let name = dotted_name(value)?;
            let root = name.split_once('.').map_or(name.as_str(), |(root, _)| root);
            let item = self.module_member_item(member).filter(|_| !self.scope.locals.contains_key(root))?;
            if !matches!(self.item_ref(item), Item::Class(_)) {
                return None;
            }
            let own = member.attr.as_str();
            if self.class_named(own) && self.items.get(own) == Some(&item) {
                return Some(own.to_owned());
            }
            self.items.insert(name.clone(), item);
            return Some(name);
        }
        let Expr::Name(class) = value else {
            return None;
        };
        let name = class.id.as_str();
        let is_builtin = matches!(name, "int" | "str" | "float" | "bool") && !self.program_binds_name(name);
        (is_builtin || self.class_named(name)).then(|| name.to_owned())
    }

    /// Record that a `type[T]` parameter is given a class by name: the copy
    /// names the class itself.
    fn solve_class(&mut self, argument: &GivenArgument, function: &StmtFunctionDef, (solution, evidence): (&mut CallSolution, &mut Instantiation)) {
        let (Some(name), Expr::Subscript(annotation)) = (self.class_argument(&argument.value), &argument.annotation) else {
            return;
        };
        if !Self::single_binding_names(&[argument.name.as_str()], &function.body).contains(argument.name.as_str()) {
            return;
        }
        let Ok(ty) = self.annotation_to_hir(&argument.value) else {
            return;
        };
        solution.classes.insert(argument.name.clone(), name);
        if let Expr::Name(param) = annotation.slice.as_ref() {
            let symbol = self.intern_name(param.id.as_str());
            if evidence.params.contains(&symbol) {
                evidence.found.push((symbol, EvidencePosition::Lower, ty));
            }
        }
    }

    /// Record the type of an argument that its parameter's own type does not
    /// take as it is, and open the type parameters the parameter mentions.
    fn solve_slot(
        &mut self,
        argument: &GivenArgument,
        params: &[String],
        (solution, open): (&mut CallSolution, &mut std::collections::BTreeSet<String>),
        body: &mut Body,
    ) {
        let Some(supplied) = self.argument_type(argument, body).filter(|_| !argument.is_rest) else {
            return;
        };
        let Some(slot) = argument.declared.map_or(Some(supplied), |declared| self.slot_for(declared, supplied)) else {
            return;
        };
        solution.slots.insert(argument.name.clone(), slot);
        open.extend(params.iter().filter(|param| mentions_one_of(&argument.annotation, [param.as_str()])).cloned());
    }

    /// The type of a parameter declared `declared` that takes a value of type
    /// `supplied` as it is, or `None` when `declared` is one.
    fn slot_for(&mut self, declared: TypeId, supplied: TypeId) -> Option<TypeId> {
        let params = self.type_params_in(declared);
        let mut evidence = Instantiation::new(params);
        self.collect_type_evidence(declared, supplied, EvidencePosition::Lower, &mut evidence);
        self.solve_type_evidence(&mut evidence);
        let instantiated = self.instantiate(declared, &evidence);
        if self.is_kept_at(supplied, instantiated) || self.holds_python_value(supplied) {
            return None;
        }
        match (self.ctx.krate.types.get(declared), self.ctx.krate.types.get(supplied)) {
            (Some(Type::Optional(_, absence)), Some(given)) if !matches!(given, Type::Optional(..)) => {
                let absent = *absence;
                Some(smelt_hir::type_normalize::optional_with(&mut self.ctx.krate.types, supplied, absent))
            }
            _ => Some(supplied),
        }
    }

    /// The type parameters `ty` mentions.
    fn type_params_in(&mut self, ty: TypeId) -> Vec<Symbol> {
        let mut names = std::collections::BTreeSet::new();
        self.free_type_params(ty, &mut names);
        names.iter().map(|name| self.intern_name(name)).collect()
    }

    /// What `supplied`, given where `declared` is written, says about the type
    /// parameters: as [`Self::collect_type_evidence`], and for an abstract
    /// collection given another container, what their items say. The items may
    /// be such collections again: a `list[str]` for `Iterable[Iterable[T]]`.
    fn collect_open_evidence(&mut self, (declared, supplied): (TypeId, TypeId), span: Span, evidence: &mut Instantiation) {
        let types = &self.ctx.krate.types;
        let present = |ty: TypeId| match types.get(ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => ty,
        };
        let (wanted, given) = (present(declared), present(supplied));
        let is_collection = |item: TypeId| matches!(types.get(present(item)), Some(Type::List(_) | Type::Set(_)));
        if let (Some(&Type::List(inner)), Some(&Type::List(held))) | (Some(&Type::Set(inner)), Some(&Type::Set(held))) = (types.get(wanted), types.get(given))
            && is_collection(inner)
        {
            self.collect_open_evidence((inner, held), span, evidence);
            return;
        }
        let item = match (types.get(wanted), types.get(given)) {
            (Some(Type::List(_)), Some(Type::List(_))) | (Some(Type::Set(_)), Some(Type::Set(_))) | (None, _) => None,
            (Some(&(Type::List(item) | Type::Set(item))), Some(_)) => Some(item),
            _ => None,
        };
        let Some(declared_item) = item else {
            self.collect_type_evidence(declared, supplied, EvidencePosition::Lower, evidence);
            return;
        };
        if let Ok(Some(supplied_item)) = self.iter_item_type(given, span) {
            self.collect_open_evidence((declared_item, supplied_item), span, evidence);
        }
    }

    /// The type `argument` has, which its lowering tells: the call lowers it
    /// again. `None` for one that has a type only where it goes, as a lambda
    /// and an empty list.
    fn argument_type(&mut self, argument: &GivenArgument, body: &mut Body) -> Option<TypeId> {
        self.supplied_type(&argument.value, argument.declared, body)
    }

    /// Probe an argument without executing it or committing a caller-side cast.
    fn supplied_type(&mut self, value: &Expr, declared: Option<TypeId>, body: &mut Body) -> Option<TypeId> {
        if value.is_lambda_expr() || is_empty_display(value) {
            return None;
        }
        let key = (value.range(), self.local_types_in(value, body));
        if let Some(known) = self.argument_types.get(&key) {
            return Some(*known);
        }
        let hint = declared.filter(|ty| self.type_params_in(*ty).is_empty());
        let enclosing = std::mem::replace(&mut self.purpose, LoweringPurpose::Type);
        // One that the hint does not fit is typed by itself.
        let hinted = self.expression_with_hint(value, body, hint);
        let lowered = hinted.or_else(|_unfit| self.expression(value, body)).ok();
        self.purpose = enclosing;
        let ty = Self::expr_ty(body, lowered?);
        // An argument inside another one is typed again with each of them.
        if enclosing == LoweringPurpose::Type {
            self.argument_types.insert(key, ty);
        } else {
            self.argument_types.clear();
        }
        Some(ty)
    }

    /// `function`, a copy of `written` that does not lower as it is, returning
    /// what it takes: a result written as the annotation of a parameter has the
    /// type that the parameter has in the copy. `None` when no annotation is
    /// written twice.
    fn with_slot_results(&mut self, function: &StmtFunctionDef, written: &StmtFunctionDef, solution: &CallSolution) -> Option<StmtFunctionDef> {
        /// Replaces the annotations.
        struct Results(Vec<(Expr, String)>, std::cell::Cell<bool>);
        impl ruff_python_ast::visitor::transformer::Transformer for Results {
            fn visit_expr(&self, expr: &mut Expr) {
                let same = self.0.iter().find(|(annotation, _)| ruff_python_ast::comparable::ComparableExpr::from(annotation) == ruff_python_ast::comparable::ComparableExpr::from(&*expr));
                if let Some((_, slot)) = same {
                    self.1.set(true);
                    *expr = name_expr(slot, expr.range());
                } else {
                    ruff_python_ast::visitor::transformer::walk_expr(self, expr);
                }
            }
        }
        let mut slots = Vec::new();
        for param in written.parameters.iter() {
            if let (Some(annotation), Some(slot)) = (param.annotation(), solution.slots.get(param.name().as_str())) {
                self.abstract_containers.insert(*slot);
                slots.push((annotation.clone(), self.type_named(*slot)));
            }
        }
        let mut retyped = written.returns.clone()?;
        // One that is itself an abstract collection has the type refused.
        if let Some(refused) = self.refused_container.take().filter(|_| self.abstract_collection_annotation_name(&retyped).is_some()) {
            let mut returning = function.clone();
            returning.returns = Some(Box::new(name_expr(&self.type_named(refused), retyped.range())));
            return Some(returning);
        }
        let results = Results(slots, std::cell::Cell::new(false));
        ruff_python_ast::visitor::transformer::Transformer::visit_expr(&results, &mut retyped);
        if !results.1.get() {
            return None;
        }
        let mut returning = function.clone();
        returning.returns = Some(retyped);
        Some(returning)
    }

    /// The types of the locals `expr` names, in the order it names them.
    fn local_types_in(&self, expr: &Expr, body: &Body) -> Vec<TypeId> {
        let mut found = Vec::new();
        ruff_python_ast::helpers::any_over_expr(expr, |part| {
            if let Expr::Name(name) = part
                && let Some(local) = self.scope.locals.get(name.id.as_str())
            {
                found.push(Self::local_ty(body, *local));
            }
            false
        });
        found
    }

    /// Whether a call of the function or method `key` may ask for a copy of it.
    fn may_be_copied(&self, key: &str) -> bool {
        match key.split_once(METHOD_OF) {
            Some((method, class)) => self.function_of_method(class, method).is_some_and(|function| self.is_open_method(&function)),
            None => self.overloads.contains_key(key) || self.generic_functions.get(key).is_some_and(|function| self.is_open_function(function)),
        }
    }

    /// Record that the function or method `key` does not lower on its own, when
    /// it is one a call makes a copy of: `error` is reported if none does.
    fn lowers_per_call(&mut self, key: &str, error: &SmeltError) -> bool {
        let is_open = self.may_be_copied(key);
        if is_open {
            self.lowered_per_call.insert(key.to_owned(), error.clone());
        }
        is_open
    }

    /// Report each function and method that neither lowers on its own nor is
    /// called, and take the items of the others out of `module`.
    ///
    /// What calls one of them without asking for a copy, because the types are
    /// its own type parameters, does not lower on its own either.
    fn finish_per_call_functions(&mut self, module: &mut Module, errors: &mut Vec<SmeltError>) {
        self.write_constraint_copies();
        let calls = std::mem::take(&mut self.uncopied_calls);
        let mut pending = self.lowered_per_call.clone().into_iter().collect::<Vec<_>>();
        let imported = calls.iter().map(|(_, callee)| callee).filter(|callee| written_elsewhere(callee).is_some());
        pending.extend(imported.filter_map(|callee| Some((callee.clone(), self.runs_per_call(callee)?))));
        while let Some((callee, error)) = pending.pop() {
            for (caller, _) in calls.iter().filter(|(_, called)| *called == callee) {
                if self.lowered_per_call.contains_key(caller) {
                    continue;
                }
                if self.lowers_per_call(caller, &error) {
                    pending.push((caller.clone(), error.clone()));
                } else {
                    errors.push(error.clone());
                }
            }
        }
        // Another module may still call what this one does not
        // ([`ProgramClasses::uncalled_definitions`]).
        let per_call = std::mem::take(&mut self.lowered_per_call);
        for name in per_call.keys() {
            if let Some(item) = self.items.get(name).copied() {
                module.items.retain(|kept| *kept != item);
            }
            self.drop_body(module, name);
        }
        // A failed module never publishes its definitions. A standalone
        // module has no later importer. Report unresolved signatures here
        // in either case so another diagnostic cannot hide them.
        if self.program_classes.module_names.is_empty() || !errors.is_empty() || !self.failed_definitions.is_empty() {
            let copies = self.program_classes.made_copies.borrow();
            for (name, error) in per_call {
                if !copies.values().any(|copy| copy.slot == self.module_slot && copy.name.is_ok() && is_instance_of(&copy.function, &name)) {
                    errors.push(error);
                }
            }
        } else {
            self.lowered_per_call = per_call;
        }
    }

    /// Whether `expr` names a value of another iterable type than a list: a
    /// tuple, a set, a dict, a `str` or a generator, whose items a list method
    /// takes.
    fn is_other_iterable(&mut self, expr: &Expr, body: &Body) -> bool {
        let ty = match expr {
            Expr::Tuple(_) | Expr::Set(_) | Expr::Dict(_) | Expr::StringLiteral(_) | Expr::Generator(_) => return true,
            _ => self.static_receiver_type(expr, body),
        };
        ty.is_some_and(|known| matches!(self.ctx.krate.types.get(known), Some(Type::Tuple(_) | Type::Set(_) | Type::Dict(..) | Type::PyStr | Type::Generator { is_async: false, .. })))
    }

    /// `list(map(f, xs))` or `list(filter(f, xs))` over a generator, which runs
    /// between the calls of `f`, as the comprehension that does the same.
    /// `map(f, xs, ys)` takes its arguments from `zip(xs, ys)`.
    fn callback_comprehension(op: ListCallbackOp, callback: &Expr, iterables: &[Expr]) -> Option<Expr> {
        let (items, others) = iterables.split_first()?;
        // A callback that is read again for each item must read the same.
        let is_read_again = callback.is_name_expr() || callback.is_lambda_expr() || callback.as_attribute_expr().is_some_and(|method| method.value.is_name_expr());
        let source = match op {
            _ if callback.is_none_literal_expr() => "[__smelt_item for __smelt_item in 0 if __smelt_item]".to_owned(),
            ListCallbackOp::Map if !others.is_empty() => {
                let taken = (0..iterables.len()).map(|position| format!("{GIVEN_ARGUMENT}{position}")).collect::<Vec<_>>().join(", ");
                format!("[f({taken}) for {taken} in zip()]")
            }
            ListCallbackOp::Map => "[f(__smelt_item) for __smelt_item in 0]".to_owned(),
            _ => "[__smelt_item for __smelt_item in 0 if f(__smelt_item)]".to_owned(),
        };
        let mut comprehension = synthesized_expression(&source, items.range()).filter(|_| is_read_again || callback.is_none_literal_expr())?;
        if let Expr::ListComp(listed) = &mut comprehension {
            let clause = listed.generators.first_mut()?;
            match &mut clause.iter {
                Expr::Call(zipped) => zipped.arguments.args = iterables.into(),
                single => *single = items.clone(),
            }
            if let Expr::Call(called) = clause.ifs.first_mut().unwrap_or(&mut listed.elt) {
                *called.func = callback.clone();
            }
        }
        Some(comprehension)
    }

    /// `all(xs)` or `any(xs)` of items that are not `bool`s, as
    /// `all(True if x else False for x in xs)`.
    fn truth_fold(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let mut folded = call.clone();
        let mut tested = synthesized_expression("(True if __smelt_item else False for __smelt_item in 0)", call.range());
        if let Some(Expr::Generator(generator)) = &mut tested
            && let ([clause], [items]) = (generator.generators.as_mut_slice(), folded.arguments.args.as_mut())
        {
            std::mem::swap(&mut clause.iter, items);
        }
        if let (Some(generator), [items]) = (tested, folded.arguments.args.as_mut()) {
            *items = generator;
        }
        self.expression(&Expr::Call(folded), body).map(Some)
    }
}
