// What the declaration of a type parameter says of it: its bound, its
// constraints and its default, from `class Box[T: Base = int]` or from
// `T = TypeVar("T", bound=Base, default=int)`.
// Included into lowering.rs via include!, so this file uses plain comments.

/// What a type parameter's declaration says, as written.
#[derive(Debug, Clone, Default)]
struct TypeParamFacts {
    /// The type every argument is a value of.
    bound: Option<Expr>,
    /// The types an argument is exactly one of.
    constraints: Vec<Expr>,
    /// The type of an argument that is left out.
    default: Option<Expr>,
}

impl TypeParamFacts {
    /// The facts of a PEP 695 parameter.
    fn of_declared(param: &ruff_python_ast::TypeParam) -> Self {
        match param {
            ruff_python_ast::TypeParam::TypeVar(variable) => {
                let (bound, constraints) = match variable.bound.as_deref() {
                    Some(Expr::Tuple(tuple)) => (None, tuple.elts.clone()),
                    bound => (bound.cloned(), Vec::new()),
                };
                Self { bound, constraints, default: variable.default.as_deref().cloned() }
            }
            ruff_python_ast::TypeParam::ParamSpec(spec) => Self { default: spec.default.as_deref().cloned(), ..Self::default() },
            ruff_python_ast::TypeParam::TypeVarTuple(tuple) => Self { default: tuple.default.as_deref().cloned(), ..Self::default() },
        }
    }

    /// The facts of `T = TypeVar("T", ..)`.
    fn of_type_var(stmt: &Stmt) -> Self {
        let Stmt::Assign(assign) = stmt else {
            return Self::default();
        };
        let Expr::Call(call) = assign.value.as_ref() else {
            return Self::default();
        };
        let keyword = |name: &str| call.arguments.find_keyword(name).map(|keyword| keyword.value.clone());
        Self {
            bound: keyword("bound"),
            constraints: call.arguments.args.iter().skip(1).cloned().collect(),
            default: keyword("default"),
        }
    }

    /// The facts of `typing.AnyStr`, named at `range`.
    fn of_any_str(range: TextRange) -> Self {
        Self { constraints: vec![name_expr("str", range), name_expr("bytes", range)], ..Self::default() }
    }
}

impl ModuleBuilder<'_> {
    /// The facts of the type parameters `names`: of the PEP 695 list `declared`
    /// for one it lists, else of the module's `TypeVar`.
    fn type_param_facts(&self, names: &[String], declared: Option<&ruff_python_ast::TypeParams>) -> Vec<TypeParamFacts> {
        names
            .iter()
            .map(|name| {
                declared
                    .and_then(|list| list.iter().find(|param| param.name().as_str() == name))
                    .map(TypeParamFacts::of_declared)
                    .or_else(|| self.type_var_facts.get(name).cloned())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// `given`, the first arguments of a use of `class`, with one for each
    /// parameter it leaves out: the default its declaration gives, which may
    /// name an earlier parameter, else no static type.
    fn completed_arguments(&mut self, class: Symbol, mut given: Vec<TypeId>, span: Span) -> Vec<TypeId> {
        let params = self.class_params(class);
        for index in given.len()..params.len() {
            let known = Instantiation { bound: params.iter().copied().zip(given.iter().copied()).collect(), ..Instantiation::new(params.clone()) };
            let filled = self.default_argument(class, index, &known).unwrap_or_else(|| {
                let name = self.ctx.krate.symbols.get(class).unwrap_or_default().to_owned();
                self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, &name)
            });
            given.push(filled);
        }
        given
    }

    /// The default of parameter `index` of `class`, where the parameters before
    /// it are what `known` says.
    fn default_argument(&mut self, class: Symbol, index: usize, known: &Instantiation) -> Option<TypeId> {
        let declared = if let Some(facts) = self.class_param_facts.get(&class) {
            let default = facts.get(index)?.default.clone()?;
            let names = self.class_params(class).iter().filter_map(|param| self.ctx.krate.symbols.get(*param).map(str::to_owned)).collect();
            let enclosing = std::mem::replace(&mut self.function_type_params, ScopedParams::of(names));
            let lowered = self.annotation_to_hir(&default).ok();
            self.function_type_params = enclosing;
            lowered?
        } else {
            self.class_item_named(class)?.type_params.get(index)?.default?
        };
        Some(self.instantiate(declared, known))
    }
}
