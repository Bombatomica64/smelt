// `functools`: `reduce`, `partial`, and the `lru_cache` / `cache` decorators.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Each API is recognized by what its name denotes through the module's
// imports (`functools.reduce`, `from functools import reduce as fold`), never
// by spelling, and lowers to ordinary typed HIR:
//
// * `reduce(f, xs[, init])` is a typed fold (`ExprKind::ListReduce`) whose
//   callback is typed by the accumulator and the element type.
// * `partial(f, *args, **kwargs)` evaluates `f`'s bound arguments once, where
//   the partial is created, and answers a typed closure over the parameters
//   left unbound; a partial bound to a name also keeps its call shape, so a
//   call through the name may still pass keywords and override a bound one.
// * `@lru_cache` / `@cache` on a module-level function is rewritten, before
//   lowering, into the undecorated function and a wrapper with the
//   function's own name and signature that consults the function's store
//   through the typed `PyMemo*` operations (`memoized_module`): a hash map
//   from the argument values to the result, or an O(1) LRU for
//   `maxsize=n` (codegen's `emitter/py_memo.rs`, the runtime's
//   `py_memo.rs`). A recursive call names the wrapper, as it does in Python,
//   so recursion is memoized.
//
// `functools.wraps` needs nothing here: a decorator's wrapper chain is
// materialized from the build-time run (`lowering/specialization.rs`), which
// already maps each `@wraps(f)` layer back to its source function.

/// The fully qualified name of `functools.partial`.
const FUNCTOOLS_PARTIAL: &str = "functools.partial";
/// The fully qualified name of `functools.reduce`.
const FUNCTOOLS_REDUCE: &str = "functools.reduce";
/// `CPython`'s `lru_cache` default `maxsize`, used by a bare `@lru_cache` and
/// by `@lru_cache()`.
const LRU_CACHE_DEFAULT_MAXSIZE: u64 = 128;

/// How many entries a memoizing decorator keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MemoBound {
    /// `@cache`, `@lru_cache(maxsize=None)`: every result is kept.
    Unbounded,
    /// `@lru_cache(maxsize=n)` with `n > 0`: least recently used eviction.
    Lru(u64),
    /// `maxsize <= 0`: `CPython` calls straight through and caches nothing.
    Disabled,
}

/// The store of one memoized function, as its wrapper's template names it.
#[derive(Debug, Clone)]
struct MemoStore {
    /// The store's identity and bound, carried by every `PyMemo*` operation.
    cache: smelt_hir::PyMemoCache,
    /// The function's return annotation: the store's value type.
    returns: Expr,
}

/// The template spellings of the three store operations a memoized
/// function's wrapper calls (`memo_store_call`). The `__smelt` prefix is the
/// one no Python source uses; each call's first argument names the store.
const MEMO_CONTAINS: &str = "__smelt_memo_contains";
/// See [`MEMO_CONTAINS`].
const MEMO_GET: &str = "__smelt_memo_get";
/// See [`MEMO_CONTAINS`].
const MEMO_STORE: &str = "__smelt_memo_store";

/// A `name = functools.partial(func, *args, **kwargs)` bound to a name of the
/// scope that binds it exactly once.
///
/// Python evaluates `func` and every bound argument once, when `partial` is
/// called; each lives in a hidden local of the scope (named with the
/// `__smelt_partial` prefix no Python source uses), so a call through the
/// name re-reads the stored values, never the source expressions.
#[derive(Debug, Clone)]
struct PartialBinding {
    /// The name the partial calls: a module function, another partial
    /// binding, or the hidden local holding a callable value.
    callee: String,
    /// The hidden locals holding the bound positional arguments, in order.
    positional: Vec<String>,
    /// Each bound keyword with the hidden local holding its value.
    keywords: Vec<(String, String)>,
    /// The local holding the partial as a closure value, which a read of the
    /// name as a value (a callback, a nested function) sees. `None` when the
    /// remaining parameters cannot be passed positionally: then the name can
    /// only be called.
    value: Option<smelt_hir::LocalId>,
}

/// One parameter a partial leaves for its callers.
#[derive(Debug, Clone)]
struct PartialParam {
    /// The parameter's source name, when the callee is a `def`.
    name: Option<String>,
    /// The type a caller passes.
    ty: TypeId,
    /// Whether a caller must pass it (no default).
    required: bool,
}

/// What a partial calls, as far as its value closure's signature is concerned.
#[derive(Debug, Clone)]
enum PartialTarget {
    /// A module function, with each parameter's name, type and requiredness.
    Function {
        /// The function's parameters.
        params: Vec<PartialParam>,
        /// The function's return type.
        return_ty: TypeId,
        /// Whether the function is generic, whose solution depends on each call.
        generic: bool,
    },
    /// A callable value (a closure, another partial's closure): positional only.
    Value(FunctionType),
}

/// Relocates every statement and expression of a synthesized fragment to one
/// source range, so its diagnostics point at the code it stands for and no
/// offset of the template text is mistaken for a real source position.
struct RelocateFragment(TextRange);

impl ruff_python_ast::visitor::transformer::Transformer for RelocateFragment {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        match stmt {
            Stmt::Assign(node) => node.range = self.0,
            Stmt::AnnAssign(node) => node.range = self.0,
            Stmt::If(node) => {
                node.range = self.0;
                for clause in &mut node.elif_else_clauses {
                    clause.range = self.0;
                }
            }
            Stmt::Return(node) => node.range = self.0,
            Stmt::Delete(node) => node.range = self.0,
            Stmt::Raise(node) => node.range = self.0,
            Stmt::Expr(node) => node.range = self.0,
            _ => {}
        }
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
    }

    fn visit_expr(&self, expr: &mut Expr) {
        ruff_python_ast::relocate::relocate_expr(expr, self.0);
    }
}

/// Parse a synthesized statement fragment and place it at `range`.
fn synthesized_statements(source: &str, range: TextRange) -> Vec<Stmt> {
    use ruff_python_ast::visitor::transformer::Transformer as _;
    // The templates are fixed text plus source identifiers, which always parse.
    let Ok(parsed) = ruff_python_parser::parse_module(source) else {
        return Vec::new();
    };
    let mut stmts: Vec<Stmt> = parsed.into_syntax().body.into_iter().collect();
    let relocate = RelocateFragment(range);
    for stmt in &mut stmts {
        relocate.visit_stmt(stmt);
    }
    stmts
}

/// Parse a synthesized expression and place it at `range`.
fn synthesized_expression(source: &str, range: TextRange) -> Option<Expr> {
    let parsed = ruff_python_parser::parse_expression(source).ok()?;
    let mut expr = *parsed.into_syntax().body;
    ruff_python_ast::relocate::relocate_expr(&mut expr, range);
    Some(expr)
}

/// A bare `Name` expression at `range`.
fn name_expr(id: &str, range: TextRange) -> Expr {
    Expr::Name(ruff_python_ast::ExprName {
        node_index: ruff_python_ast::AtomicNodeIndex::default(),
        range,
        id: ruff_python_ast::name::Name::new(id),
        ctx: ruff_python_ast::ExprContext::Load,
    })
}

impl ModuleBuilder<'_> {
    // -----------------------------------------------------------------------
    // `@lru_cache` / `@cache`
    // -----------------------------------------------------------------------

    /// The module with every memoized module-level function rewritten (see
    /// [`Self::memoized_function`]), or `None` when no function is memoized.
    ///
    /// The rewrite runs before any lowering, so the memoized function is
    /// declared, specialized and lowered like any undecorated `def`: the
    /// build-time materialization never sees the decorator it replaces.
    fn memoized_module(&mut self, module: &ModModule) -> Result<Option<ModModule>, Vec<SmeltError>> {
        let mut stmts: Vec<Stmt> = Vec::with_capacity(module.body.len());
        let mut rewritten = false;
        let mut errors = Vec::new();
        for stmt in &module.body {
            let Stmt::FunctionDef(func) = stmt else {
                stmts.push(stmt.clone());
                continue;
            };
            let rewrite = match self.memo_decorator(func) {
                Ok(Some(bound)) => self.memoized_function(func, bound).map(Some),
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            match rewrite {
                Ok(Some(replacement)) => {
                    stmts.extend(replacement);
                    rewritten = true;
                }
                Ok(None) => stmts.push(stmt.clone()),
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        if !rewritten {
            return Ok(None);
        }
        let mut rewritten_module = module.clone();
        rewritten_module.body = stmts.into_iter().collect();
        Ok(Some(rewritten_module))
    }

    /// The memoizing decorator on a module-level function, if it has one.
    ///
    /// A decorator matches when every binding reaching it denotes
    /// `functools.lru_cache` or `functools.cache` (bare, called, dotted or
    /// aliased alike). Memoization composes with no other decorator here, so
    /// one stacked with another is refused, as is any `maxsize` that is not a
    /// literal integer or `None`.
    fn memo_decorator(&self, func: &StmtFunctionDef) -> Result<Option<MemoBound>, SmeltError> {
        let scope = EvalScope::Module { at: func.range.start() };
        let mut found = None;
        for decorator in &func.decorator_list {
            let (callee, call) = match &decorator.expression {
                Expr::Call(call) => (call.func.as_ref(), Some(call)),
                other => (other, None),
            };
            let Some(resolution) = self.bindings.resolve(callee, scope) else {
                continue;
            };
            let qualified = resolution.qualified_name();
            let is_lru = qualified == Some("functools.lru_cache");
            let is_cache = qualified == Some("functools.cache");
            if !is_lru && !is_cache {
                let names_memo = resolution.describe().contains("'functools.lru_cache'")
                    || resolution.describe().contains("'functools.cache'");
                if names_memo {
                    return Err(SmeltError::ambiguous_binding(
                        self.span(decorator.range),
                        func.name.as_str(),
                        &dotted_name(callee).unwrap_or_default(),
                        &resolution.describe(),
                    ));
                }
                continue;
            }
            let span = self.span(decorator.range);
            let bound = Self::memo_bound(is_cache, call, span)?;
            if found.is_some() {
                return Err(SmeltError::unsupported(span, "a function memoized twice is not supported"));
            }
            found = Some(bound);
        }
        if found.is_some() && func.decorator_list.len() > 1 {
            return Err(SmeltError::unsupported(
                self.span(func.range),
                format!(
                    "`{}`: `lru_cache`/`cache` stacked with another decorator is not supported; memoize an undecorated function",
                    func.name
                ),
            ));
        }
        Ok(found)
    }

    /// The bound of `@cache` or `@lru_cache`, written alone or as `call`.
    fn memo_bound(is_cache: bool, call: Option<&ruff_python_ast::ExprCall>, span: Span) -> Result<MemoBound, SmeltError> {
        match (is_cache, call) {
            (true, None) => Ok(MemoBound::Unbounded),
            (true, Some(_)) => Err(SmeltError::unsupported(span, "`functools.cache` takes the function itself; write `@cache` without a call")),
            (false, None) => Ok(MemoBound::Lru(LRU_CACHE_DEFAULT_MAXSIZE)),
            (false, Some(arguments)) => Self::lru_cache_bound(arguments, span),
        }
    }

    /// The bound of the memoizing decorator `expr` of a function inside a
    /// function, which names what the module imports when it runs.
    fn nested_memo_bound(&self, expr: &Expr) -> Result<Option<MemoBound>, SmeltError> {
        let (callee, call) = match expr {
            Expr::Call(call) => (call.func.as_ref(), Some(call)),
            other => (other, None),
        };
        match self.qualified_reference(callee).as_deref() {
            Some("functools.cache") => Self::memo_bound(true, call, self.span(expr.range())).map(Some),
            Some("functools.lru_cache") => Self::memo_bound(false, call, self.span(expr.range())).map(Some),
            _ => Ok(None),
        }
    }

    /// The bound an `@lru_cache(...)` call states: `maxsize` positionally or
    /// by keyword (a literal integer or `None`), and `typed` as a literal
    /// bool. Parameters are statically typed, so `typed=True` (which keeps
    /// `1` and `1.0` apart) changes nothing a parameter can receive.
    fn lru_cache_bound(call: &ruff_python_ast::ExprCall, span: Span) -> Result<MemoBound, SmeltError> {
        let mut maxsize: Option<&Expr> = None;
        match call.arguments.args.as_ref() {
            [] => {}
            [only] => maxsize = Some(only),
            _ => return Err(SmeltError::unsupported(span, "`lru_cache` takes at most one positional argument")),
        }
        for keyword in &call.arguments.keywords {
            match keyword.arg.as_ref().map(ruff_python_ast::Identifier::as_str) {
                Some("maxsize") if maxsize.is_none() => maxsize = Some(&keyword.value),
                Some("typed") if matches!(keyword.value, Expr::BooleanLiteral(_)) => {}
                _ => {
                    return Err(SmeltError::unsupported(
                        span,
                        "`lru_cache` supports `maxsize=` (an integer literal or None) and `typed=` (a bool literal)",
                    ));
                }
            }
        }
        let Some(stated) = maxsize else {
            return Ok(MemoBound::Lru(LRU_CACHE_DEFAULT_MAXSIZE));
        };
        match stated {
            Expr::NoneLiteral(_) => Ok(MemoBound::Unbounded),
            Expr::NumberLiteral(number) => match &number.value {
                Number::Int(int) => Ok(int.as_u64().map_or(MemoBound::Disabled, |size| {
                    if size == 0 { MemoBound::Disabled } else { MemoBound::Lru(size) }
                })),
                _ => Err(SmeltError::unsupported(span, "`lru_cache` maxsize must be an integer or None")),
            },
            Expr::UnaryOp(unary) if matches!(unary.op, RuffUnaryOp::USub) && matches!(unary.operand.as_ref(), Expr::NumberLiteral(_)) => {
                        // A negative size is treated as 0: no caching.
                Ok(MemoBound::Disabled)
            }
            _ => Err(SmeltError::unsupported(
                span,
                "`lru_cache` maxsize must be an integer literal or None",
            )),
        }
    }

    /// Rewrite one memoized module-level function into the statements that
    /// implement it:
    ///
    /// ```text
    /// def __smelt_uncached_f(a: A, b: B) -> R: <f's body>
    /// def f(a: A, b: B = default) -> R:
    ///     __smelt_key = (a, b)
    ///     if __smelt_memo_contains(__smelt_memo_f, __smelt_key):
    ///         return __smelt_memo_get(__smelt_memo_f, __smelt_key)
    ///     __smelt_value = __smelt_uncached_f(a, b)
    ///     __smelt_memo_store(__smelt_memo_f, __smelt_key, __smelt_value)
    ///     return __smelt_value
    /// ```
    ///
    /// `__smelt_memo_f` is no value: it names `f`'s store, recorded in
    /// `memo_stores`, and each `__smelt_memo_*` call lowers to the typed
    /// operation on it (`memo_store_call`). Codegen declares the store inside
    /// the wrapper as a `HashMap<K, R>` (`@cache`, `maxsize=None`) or an
    /// O(1) LRU of `maxsize` entries.
    ///
    /// Behaviour: the body runs once per distinct argument tuple (until it
    /// is evicted), exactly when `CPython`'s `lru_cache` runs it. A recursive
    /// call in the body names `f`, the wrapper, so it is memoized too. The
    /// result is stored after the body returns: the unbounded store sets the
    /// key even if a recursive call stored it meanwhile, the bounded one keeps
    /// that entry (`CPython`'s two wrappers do the same). A bounded hit makes
    /// its entry the most recently used, and a store into a full bounded
    /// cache evicts the least recently used entry first. A body that raises
    /// stores nothing.
    ///
    /// Types: the store is keyed by `K`, the parameter type for one parameter,
    /// the tuple of them for several and `bool` (one key, `True`) for none,
    /// and holds `R`, the declared return type, so every read is typed.
    /// Parameters must key it by value: `int`, `str`, `bool` and tuples of
    /// them (`annotation_is_value_hashable`).
    fn memoized_function(&mut self, func: &StmtFunctionDef, bound: MemoBound) -> Result<Vec<Stmt>, SmeltError> {
        let name = func.name.as_str();
        let span = self.span(func.range);
        let refuse = |why: &str| Err(SmeltError::unsupported(span, format!("`{name}` cannot be memoized: {why}")));
        let mut undecorated = func.clone();
        undecorated.decorator_list = Vec::new().into_iter().collect();
        let capacity = match bound {
            // `maxsize=0` caches nothing: the function is called as written.
            MemoBound::Disabled => return Ok(vec![Stmt::FunctionDef(undecorated)]),
            MemoBound::Unbounded => None,
            MemoBound::Lru(maxsize) => Some(maxsize),
        };
        if func.is_async {
            return refuse("an `async def` caches its coroutine, which can be awaited once");
        }
        let params = &func.parameters;
        if params.vararg.is_some() || params.kwarg.is_some() {
            return refuse("`*args` / `**kwargs` parameters are not supported");
        }
        let Some(returns) = func.returns.as_deref() else {
            return refuse("it needs a return annotation, the type of its cached values");
        };
        let positional: Vec<&ruff_python_ast::ParameterWithDefault> =
            params.posonlyargs.iter().chain(&params.args).collect();
        let all: Vec<&ruff_python_ast::ParameterWithDefault> =
            positional.iter().copied().chain(&params.kwonlyargs).collect();
        let scope = EvalScope::Module { at: func.range.start() };
        for param in &all {
            let Some(annotation) = param.parameter.annotation.as_deref() else {
                return refuse(&format!("parameter `{}` needs an annotation, the type of its cache key", param.parameter.name));
            };
            if !self.annotation_is_value_hashable(annotation, scope) {
                return refuse(&format!(
                    "parameter `{}` cannot key the cache (int, str, bool and tuples of them can)",
                    param.parameter.name
                ));
            }
        }

        let range = TextRange::empty(func.range.start());
        let uncached = format!("__smelt_uncached_{name}");
        let store = format!("__smelt_memo_{name}");
        self.memo_stores.insert(
            store.clone(),
            MemoStore {
                cache: smelt_hir::PyMemoCache {
                    function: format!("{}.{name}", module_name_from_path(&self.path)),
                    capacity,
                },
                returns: returns.clone(),
            },
        );

        // The body under a hidden name. Its own defaults are never used (the
        // wrapper always passes every argument), so it declares none.
        let mut inner = undecorated.clone();
        inner.name = ruff_python_ast::Identifier::new(uncached.as_str(), func.name.range);
        for param in inner.parameters.posonlyargs.iter_mut().chain(inner.parameters.args.iter_mut()).chain(inner.parameters.kwonlyargs.iter_mut()) {
            param.default = None;
        }

        let names: Vec<&str> = all.iter().map(|param| param.parameter.name.as_str()).collect();
        let key = match names.as_slice() {
            [] => "True".to_owned(),
            [only] => (*only).to_owned(),
            several => format!("({})", several.join(", ")),
        };
        let call_args = positional
            .iter()
            .map(|param| param.parameter.name.as_str().to_owned())
            .chain(params.kwonlyargs.iter().map(|param| format!("{0}={0}", param.parameter.name)))
            .collect::<Vec<_>>()
            .join(", ");
        let wrapper_body = format!(
            "__smelt_key = {key}\n\
             if {MEMO_CONTAINS}({store}, __smelt_key):\n    return {MEMO_GET}({store}, __smelt_key)\n\
             __smelt_value = {uncached}({call_args})\n\
             {MEMO_STORE}({store}, __smelt_key, __smelt_value)\n\
             return __smelt_value\n"
        );
        let mut wrapper = undecorated;
        wrapper.body = synthesized_statements(&wrapper_body, range).into_iter().collect();
        Ok(vec![Stmt::FunctionDef(inner), Stmt::FunctionDef(wrapper)])
    }

    /// The statements that a memoized function inside a function is. Python
    /// makes a cache each time the `def` runs, so the store is a variable
    /// beside the function:
    ///
    /// ```text
    /// def __smelt_uncached_f(a: A, b: B) -> R: <f's body>
    /// __smelt_memo_f: dict[tuple[A, B], R] = {}
    /// def f(a: A, b: B = default) -> R:
    ///     __smelt_key = (a, b)
    ///     if __smelt_key in __smelt_memo_f:
    ///         return __smelt_memo_f[__smelt_key]
    ///     __smelt_value = __smelt_uncached_f(a, b)
    ///     __smelt_memo_f[__smelt_key] = __smelt_value
    ///     return __smelt_value
    /// ```
    ///
    /// With a `maxsize` a hit moves its entry to the end, and a store into a
    /// full cache drops the first one, the least recently used.
    fn nested_memoized_function(&self, func: &StmtFunctionDef, bound: MemoBound) -> Result<Vec<Stmt>, SmeltError> {
        let name = func.name.as_str();
        let refuse = |why: &str| Err(SmeltError::unsupported(self.span(func.range), format!("`{name}` cannot be memoized: {why}")));
        let mut wrapper = func.clone();
        wrapper.decorator_list = Vec::new().into_iter().collect();
        if bound == MemoBound::Disabled {
            return Ok(vec![Stmt::FunctionDef(wrapper)]);
        }
        let params = &func.parameters;
        if func.is_async || params.vararg.is_some() || params.kwarg.is_some() {
            return refuse("`async def`, `*args` and `**kwargs` are not supported");
        }
        let positional = params.posonlyargs.iter().chain(&params.args).map(|param| param.name().to_string());
        let by_keyword = params.kwonlyargs.iter().map(|param| format!("{0}={0}", param.name()));
        let given = positional.chain(by_keyword).collect::<Vec<_>>().join(", ");
        let types = params.iter_non_variadic_params().map(|param| param.parameter.annotation.as_deref().cloned()).collect::<Option<Vec<_>>>();
        let (Some(types), Some(returns)) = (types, func.returns.as_deref()) else {
            return refuse("it needs the types of its parameters and of its result");
        };
        let names = params.iter_non_variadic_params().map(|param| param.name().as_str()).collect::<Vec<_>>();
        let (key, key_type) = match names.as_slice() {
            [] => ("True".to_owned(), "bool"),
            [only] => ((*only).to_owned(), "x"),
            several => (format!("({})", several.join(", ")), "tuple[x]"),
        };
        let (hit, full) = match bound {
            MemoBound::Lru(maxsize) => (
                "    del __smelt_memo[__smelt_key]\n    __smelt_memo[__smelt_key] = __smelt_hit\n",
                format!("if __smelt_key in __smelt_memo:\n    return __smelt_value\nif len(__smelt_memo) >= {maxsize}:\n    for __smelt_oldest in __smelt_memo:\n        del __smelt_memo[__smelt_oldest]\n        break\n"),
            ),
            _ => ("", String::new()),
        };
        let range = TextRange::empty(func.range.start());
        let named_store = |template: &str| synthesized_statements(&template.replace("__smelt_memo", &format!("__smelt_memo_{name}")), range);
        let mut stmts = named_store(&format!("__smelt_memo: dict[{key_type}, x] = {{}}\n"));
        if let Some(Stmt::AnnAssign(store)) = stmts.first_mut()
            && let Expr::Subscript(dict) = store.annotation.as_mut()
            && let Expr::Tuple(pair) = dict.slice.as_mut()
            && let [keyed, value] = pair.elts.as_mut_slice()
        {
            *value = returns.clone();
            match (keyed, types.as_slice()) {
                (Expr::Subscript(tuple), _) => {
                    if let Some(mut items) = synthesized_expression("(x, x)", range) {
                        if let Expr::Tuple(list) = &mut items {
                            list.elts = types;
                        }
                        *tuple.slice = items;
                    }
                }
                (single, [only]) => *single = only.clone(),
                _ => {}
            }
        }
        let mut inner = wrapper.clone();
        inner.name = ruff_python_ast::Identifier::new(format!("__smelt_uncached_{name}"), func.name.range);
        let own = &mut inner.parameters;
        own.posonlyargs.iter_mut().chain(own.args.iter_mut()).chain(own.kwonlyargs.iter_mut()).for_each(|param| param.default = None);
        wrapper.body = named_store(&format!(
            "__smelt_key = {key}\n\
             if __smelt_key in __smelt_memo:\n    __smelt_hit = __smelt_memo[__smelt_key]\n{hit}    return __smelt_hit\n\
             __smelt_value = __smelt_uncached_{name}({given})\n\
             {full}\
             __smelt_memo[__smelt_key] = __smelt_value\n\
             return __smelt_value\n"
        ))
        .into_iter()
        .collect();
        stmts.insert(0, Stmt::FunctionDef(inner));
        stmts.push(Stmt::FunctionDef(wrapper));
        Ok(stmts)
    }

    /// Lower a store operation of a memoized function's wrapper
    /// (`memoized_function`'s template), or `None` when `call` is not one.
    ///
    /// The template calls `__smelt_memo_contains(store, key)`,
    /// `__smelt_memo_get(store, key)` and `__smelt_memo_store(store, key,
    /// value)`, whose first argument is a store `memo_stores` recorded; a call
    /// of those names on anything else is no store operation, so it lowers as
    /// an ordinary call. Types: `contains` is a `bool`, `get` the function's
    /// declared return type `R` and `store` takes an `R` and is `None`, so a
    /// hit reaches the caller at the type the body returns.
    fn memo_store_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Name(callee) = call.func.as_ref() else {
            return Ok(None);
        };
        let operation = callee.id.as_str();
        if ![MEMO_CONTAINS, MEMO_GET, MEMO_STORE].contains(&operation) {
            return Ok(None);
        }
        let (store, key_arg, value_arg) = match call.arguments.args.as_ref() {
            [Expr::Name(store), key] if operation != MEMO_STORE => (store, key, None),
            [Expr::Name(store), key, value] if operation == MEMO_STORE => (store, key, Some(value)),
            _ => return Ok(None),
        };
        let Some(memo) = self.memo_stores.get(store.id.as_str()).cloned() else {
            return Ok(None);
        };
        let span = self.span(call.range());
        let value_ty = self.annotation_to_hir(&memo.returns)?;
        let key = self.expression(key_arg, body)?;
        let (kind, ty) = match value_arg {
            None if operation == MEMO_CONTAINS => (
                ExprKind::PyMemoContains { key, cache: memo.cache, value_ty },
                self.intern_type(Type::Bool),
            ),
            None => (ExprKind::PyMemoGet { key, cache: memo.cache, value_ty }, value_ty),
            Some(stored) => {
                let value = self.expression(stored, body)?;
                (
                    ExprKind::PyMemoStore { key, value, cache: memo.cache, value_ty },
                    self.intern_type(Type::UNDEFINED),
                )
            }
        };
        Ok(Some(body.push_expr(HirExpr { kind, ty, span })))
    }

    /// Whether an annotation names a type whose values hash and compare by
    /// value in Rust exactly as in Python, so they key a memo store: `int`,
    /// `str`, `bool`, and tuples of up to six of them. `float` keys are
    /// refused rather than cached wrongly: Rust's `f64` has no `Hash`, and
    /// Python's rules (`-0.0` and `0.0` are one key, a NaN matches only
    /// itself) would need a key adapter; optional keys are refused too.
    ///
    /// Names are resolved by binding at the `def` (`EvalScope::Module`), so a
    /// program class that happens to be called `str` is never mistaken for
    /// the builtin, and `typing.Tuple` is recognized under any spelling.
    fn annotation_is_value_hashable(&self, annotation: &Expr, scope: EvalScope) -> bool {
        let denotes = |expr: &Expr, qualified: &[&str]| {
            self.bindings
                .resolve(expr, scope)
                .and_then(|resolution| resolution.qualified_name().map(str::to_owned))
                .is_some_and(|name| qualified.contains(&name.as_str()))
        };
        match annotation {
            Expr::Name(_) | Expr::Attribute(_) => {
                denotes(annotation, &["builtins.int", "builtins.str", "builtins.bool"])
            }
            Expr::Subscript(subscript) if denotes(&subscript.value, &["builtins.tuple", "typing.Tuple"]) => {
                let members: Vec<&Expr> = match subscript.slice.as_ref() {
                    Expr::Tuple(tuple) => tuple.elts.iter().collect(),
                    other => vec![other],
                };
                (1..=6).contains(&members.len())
                    && members.iter().all(|member| self.annotation_is_value_hashable(member, scope))
            }
            _ => false,
        }
    }

    // -----------------------------------------------------------------------
    // `functools.reduce`
    // -----------------------------------------------------------------------

    /// Lower `functools.reduce(function, iterable[, initial])`, or `None` when
    /// `call` is not one.
    ///
    /// Behaviour: the accumulator starts at `initial` (or the first item, the
    /// fold then running over the rest), and each item in order replaces it
    /// with `function(accumulator, item)`; an empty iterable without
    /// `initial` raises `TypeError("reduce() of empty iterable with no
    /// initial value")`, catchable as Python's. Types: the accumulator is the
    /// type of `initial` (the element type without one), `function` is typed
    /// `(accumulator, element) -> accumulator`, and a function returning
    /// another type is refused rather than widened.
    fn functools_reduce_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.qualified_callee(call).as_deref() != Some(FUNCTOOLS_REDUCE) {
            return Ok(None);
        }
        let span = self.span(call.range());
        if !call.arguments.keywords.is_empty() || call.arguments.args.iter().any(|arg| matches!(arg, Expr::Starred(_))) {
            return Err(SmeltError::unsupported(span, "reduce() takes its arguments positionally"));
        }
        let (function, iterable, initial) = match call.arguments.args.as_ref() {
            [function, iterable] => (function, iterable, None),
            [function, iterable, initial] => (function, iterable, Some(initial)),
            _ => return Err(SmeltError::unsupported(span, "reduce() takes a function, an iterable and an optional initial value")),
        };
        let mut list = self.expression(iterable, body)?;
        if let Some(collected) = self.generator_as_list(list, body) {
            list = collected;
        }
        let mut list_ty = Self::expr_ty(body, list);
        let Some(Type::List(item_ty)) = self.ctx.krate.types.get(list_ty).cloned() else {
            return Err(SmeltError::unsupported(
                self.span(iterable.range()),
                "reduce() iterates a list or a generator here; convert the iterable with list(...)",
            ));
        };
        let seed = initial.map(|value| self.expression(value, body)).transpose()?;
        let mut acc_ty = seed.map_or(item_ty, |value| Self::expr_ty(body, value));
        let mut callback = self.python_callback_argument(function, &[acc_ty, item_ty], body)?;
        // A sum of members beside numbers is a number.
        if callback.return_ty != acc_ty && self.is_value_beside(item_ty) {
            list = self.numbers_of_members(list, iterable.range(), body)?;
            list_ty = Self::expr_ty(body, list);
            let number_ty = self.list_element_type(list_ty).unwrap_or(item_ty);
            acc_ty = seed.map_or(number_ty, |value| Self::expr_ty(body, value));
            callback = self.python_callback_argument(function, &[acc_ty, number_ty], body)?;
        }
        if callback.return_ty != acc_ty {
            return Err(SmeltError::unsupported(
                self.span(function.range()),
                format!(
                    "reduce() function returns {} where the accumulator is {}; give the initial value the result's type",
                    self.type_display(callback.return_ty),
                    self.type_display(acc_ty)
                ),
            ));
        }
        if seed.is_some() {
            return Ok(Some(body.push_expr(HirExpr {
                kind: ExprKind::ListReduce { list, initial: seed, callback: callback.expr, from_right: false },
                ty: acc_ty,
                span,
            })));
        }
        // No initial value: an empty list raises Python's `TypeError` before
        // the fold, which then always has a first item to start from.
        let block = body.push_block(span);
        let items = body.push_local(self.synthetic_local("__smelt_reduce_items", list_ty, false, span));
        let pat = body.push_pattern(HirPattern::Binding(items));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty: list_ty, value: Some(list) });
        let guard = synthesized_statements(
            "if not __smelt_reduce_items:\n    raise TypeError(\"reduce() of empty iterable with no initial value\")\n",
            call.range(),
        );
        self.with_block_scope(|this| {
            this.scope.locals.insert("__smelt_reduce_items".to_owned(), items);
            guard.iter().try_for_each(|stmt| this.statement_in_block(stmt, body, block))
        })?;
        let read = body.push_expr(HirExpr { kind: ExprKind::Local(items), ty: list_ty, span });
        let fold = body.push_expr(HirExpr {
            kind: ExprKind::ListReduce { list: read, initial: None, callback: callback.expr, from_right: false },
            ty: acc_ty,
            span,
        });
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(fold);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty: acc_ty, span })))
    }

    /// A type as a Python programmer reads it, for diagnostics.
    fn type_display(&self, ty: TypeId) -> String {
        match self.ctx.krate.types.get(ty) {
            Some(Type::PyInt | Type::Int) => "int".to_owned(),
            Some(Type::Float) => "float".to_owned(),
            Some(Type::String) => "str".to_owned(),
            Some(Type::Bool) => "bool".to_owned(),
            Some(other) => format!("{other:?}"),
            None => "an unknown type".to_owned(),
        }
    }

    // -----------------------------------------------------------------------
    // `functools.partial`
    // -----------------------------------------------------------------------

    /// Record `name = functools.partial(func, *args, **kwargs)` as a
    /// [`PartialBinding`] when this scope binds `name` exactly once (else the
    /// assignment lowers as any other, its value being the partial's closure).
    ///
    /// Behaviour: `func` (unless it names a module function, which cannot be
    /// rebound in place) and the bound arguments are evaluated once, here, in
    /// source order, into hidden locals (`bind_partial`). The name itself is
    /// bound to the closure a read of it as a value answers. Answers whether
    /// the statement was recorded.
    fn record_partial_binding(
        &mut self,
        assign: &StmtAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<bool, SmeltError> {
        let ([Expr::Name(target)], Expr::Call(call)) = (assign.targets.as_slice(), assign.value.as_ref()) else {
            return Ok(false);
        };
        if self.qualified_callee(call).as_deref() != Some(FUNCTOOLS_PARTIAL) {
            return Ok(false);
        }
        let name = target.id.as_str();
        let single = if self.scope.is_module {
            self.module_single_binding.contains(name) && !self.items.contains_key(name)
        } else {
            self.scope.single_binding.contains(name)
        };
        if !single || self.scope.locals.contains_key(name) || self.scope.globals.contains(name) {
            return Ok(false);
        }
        let span = self.span(assign.range);
        let mut binding = self.bind_partial(call, body, block)?;
        if let Some((lambda, param_tys, return_ty)) = self.partial_value_lambda(&binding, body, call.range()) {
            let closure = self.lambda_closure(&lambda, &param_tys, return_ty, body)?;
            let ty = Self::expr_ty(body, closure.expr);
            let local = body.push_local(LocalDecl { name: Some(self.intern_name(name)), ty, mutable: false, span });
            let pat = body.push_pattern(HirPattern::Binding(local));
            body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(closure.expr) });
            self.scope.locals.insert(name.to_owned(), local);
            binding.value = Some(local);
        }
        self.scope.partials.insert(name.to_owned(), binding);
        Ok(true)
    }

    /// Evaluate a `partial(func, *args, **kwargs)` call's operands into
    /// hidden immutable locals of `block`, in source order, and answer the
    /// binding that reads them. A `func` naming a module function or a
    /// partial binding is called by name instead of stored.
    fn bind_partial(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<PartialBinding, SmeltError> {
        let span = self.span(call.range());
        let Some((func, args)) = call.arguments.args.split_first() else {
            return Err(SmeltError::unsupported(span, "partial() needs the function to bind"));
        };
        if call.arguments.args.iter().any(|arg| matches!(arg, Expr::Starred(_))) {
            return Err(SmeltError::unsupported(span, "partial() does not support `*args` unpacking"));
        }
        // Unique within the body: no two partials share a hidden name.
        let slot = body.locals.len();
        let hidden = |this: &mut Self, arena: &mut Body, label: String, value: &Expr| -> Result<String, SmeltError> {
            let lowered = this.expression(value, arena)?;
            let ty = Self::expr_ty(arena, lowered);
            let hidden_name = format!("__smelt_partial_{slot}_{label}");
            // Named as the closures capturing it name it (`closure_captures`).
            let symbol = this.intern_name(&hidden_name);
            let local = arena.push_local(LocalDecl { name: Some(symbol), ty, mutable: false, span });
            let pat = arena.push_pattern(HirPattern::Binding(local));
            arena.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(lowered) });
            this.scope.locals.insert(hidden_name.clone(), local);
            Ok(hidden_name)
        };
        let callee = if let Some(named) = self.direct_partial_callee(func) {
            named
        } else {
            let stored = hidden(self, body, "func".to_owned(), func)?;
            let stored_ty = self.scope.locals.get(&stored).map(|local| Self::local_ty(body, *local));
            if !stored_ty.is_some_and(|ty| matches!(self.ctx.krate.types.get(ty), Some(Type::Function(_)))) {
                return Err(SmeltError::unsupported(self.span(func.range()), "partial() needs a callable"));
            }
            stored
        };
        let mut positional = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            positional.push(hidden(self, body, format!("arg{index}"), arg)?);
        }
        let mut keywords = Vec::new();
        for keyword in &call.arguments.keywords {
            let Some(arg) = keyword.arg.as_ref() else {
                return Err(SmeltError::unsupported(span, "partial() does not support `**kwargs` unpacking"));
            };
            let hidden_name = hidden(self, body, format!("kw_{arg}"), &keyword.value)?;
            keywords.push((arg.as_str().to_owned(), hidden_name));
        }
        Ok(PartialBinding { callee, positional, keywords, value: None })
    }

    /// The name a partial can call `func` by without storing it: a module
    /// function not shadowed here or a partial binding of this scope. `None`
    /// for any other callable, which the partial stores when it is created.
    fn direct_partial_callee(&self, func: &Expr) -> Option<String> {
        let Expr::Name(name) = func else {
            return None;
        };
        let spelled = name.id.as_str();
        if let Some(binding) = self.scope.partials.get(spelled)
            && self.scope.locals.get(spelled).copied() == binding.value
        {
            return Some(spelled.to_owned());
        }
        if self.scope.locals.contains_key(spelled) {
            return None;
        }
        let item = self.items.get(spelled)?;
        matches!(self.item_ref(*item), Item::Function(_)).then(|| spelled.to_owned())
    }

    /// What `callee` (a [`PartialBinding::callee`]) calls, for the signature
    /// of a value closure over it.
    fn partial_target(&self, callee: &str, body: &Body) -> Option<PartialTarget> {
        let value_local = match self.scope.partials.get(callee) {
            Some(binding) => Some(binding.value?),
            None => self.scope.locals.get(callee).copied(),
        };
        if let Some(local) = value_local {
            let Some(Type::Function(function)) = self.ctx.krate.types.get(Self::local_ty(body, local)).cloned() else {
                return None;
            };
            return Some(PartialTarget::Value(function));
        }
        let Item::Function(function) = self.item_ref(*self.items.get(callee)?).clone() else {
            return None;
        };
        let required = function.required_params.unwrap_or(function.params.len());
        let params = function
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| PartialParam {
                name: self.ctx.krate.symbols.get(param.name).map(str::to_owned),
                ty: param.ty,
                required: index < required,
            })
            .collect();
        Some(PartialTarget::Function {
            params,
            return_ty: function.return_ty,
            generic: !function.type_params.is_empty(),
        })
    }

    /// The lambda a partial is as a value, with its parameter types and
    /// return type: it takes the callee's parameters the partial leaves
    /// unbound and required, in order, and calls the callee with the bound
    /// arguments followed by its own, plus the bound keywords. A parameter
    /// with a default is left to its default, as a positional caller that
    /// stops before it does.
    ///
    /// Types: each parameter keeps the callee's declared type and the result
    /// is the callee's return type, so the closure is as typed as the `def`.
    ///
    /// `None` when no positional signature exists: a required parameter
    /// after a keyword-bound one can only be passed by keyword, a stored
    /// callable called with keywords has no parameter names here, and a
    /// generic callee's parameter types are only solved per call.
    fn partial_value_lambda(
        &self,
        binding: &PartialBinding,
        body: &Body,
        range: TextRange,
    ) -> Option<(ruff_python_ast::ExprLambda, Vec<TypeId>, Option<TypeId>)> {
        let (remaining, return_ty): (Vec<TypeId>, TypeId) = match self.partial_target(&binding.callee, body)? {
            PartialTarget::Function { params, return_ty, generic } => {
                if generic {
                    return None;
                }
                let mut open = Vec::new();
                let mut after_keyword = false;
                for param in params.into_iter().skip(binding.positional.len()) {
                    let bound = param
                        .name
                        .as_ref()
                        .is_some_and(|name| binding.keywords.iter().any(|(keyword, _)| keyword == name));
                    if bound {
                        after_keyword = true;
                    } else if param.required {
                        if after_keyword {
                            return None;
                        }
                        open.push(param.ty);
                    }
                }
                (open, return_ty)
            }
            PartialTarget::Value(function) => {
                if !binding.keywords.is_empty() || function.rest.is_some() {
                    return None;
                }
                let required = function.required_params.unwrap_or(function.params.len());
                let open = function
                    .params
                    .iter()
                    .enumerate()
                    .skip(binding.positional.len())
                    .filter(|(index, _)| *index < required)
                    .map(|(_, ty)| *ty)
                    .collect();
                (open, function.return_ty)
            }
        };
        let own: Vec<String> = (0..remaining.len()).map(|index| format!("__smelt_partial_param_{index}")).collect();
        let mut args = binding.positional.clone();
        args.extend(own.iter().cloned());
        args.extend(binding.keywords.iter().map(|(keyword, hidden)| format!("{keyword}={hidden}")));
        let source = format!("lambda {}: {}({})", own.join(", "), binding.callee, args.join(", "));
        let Some(Expr::Lambda(lambda)) = synthesized_expression(&source, range) else {
            return None;
        };
        Some((lambda, remaining, Some(return_ty)))
    }

    /// `functools.partial(...)` as an expression (not bound to a name of its
    /// own): a block that evaluates `func` and the bound arguments once, when
    /// the expression runs (`bind_partial`), and answers the closure over the
    /// parameters left unbound (`partial_value_lambda`). The hidden locals
    /// are visible to the closure only.
    fn functools_partial_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if self.qualified_callee(call).as_deref() != Some(FUNCTOOLS_PARTIAL) {
            return Ok(None);
        }
        let span = self.span(call.range());
        let block = body.push_block(span);
        let closure = self.with_block_scope(|this| {
            let binding = this.bind_partial(call, body, block)?;
            let Some((lambda, param_tys, return_ty)) = this.partial_value_lambda(&binding, body, call.range()) else {
                return Err(SmeltError::unsupported(
                    span,
                    "this partial() cannot be used as a value: a parameter it leaves unbound can only be passed by keyword, or the function is generic; bind it to a name and call it",
                ));
            };
            this.lambda_closure(&lambda, &param_tys, return_ty, body)
        })?;
        let ty = Self::expr_ty(body, closure.expr);
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(closure.expr);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty, span })))
    }

    /// A call through a [`PartialBinding`] name: the callee called with the
    /// bound positional arguments, then the call's own, and the bound
    /// keywords merged under the call's (a keyword the call passes overrides
    /// the bound one, as `partial` does). `None` when `call` does not call a
    /// partial binding of this scope.
    ///
    /// The synthesized call lowers as a written one, so argument checking,
    /// defaults and coercions are the callee's own.
    fn partial_binding_call(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
        type_hint: Option<TypeId>,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Name(callee) = call.func.as_ref() else {
            return Ok(None);
        };
        let Some(binding) = self.scope.partials.get(callee.id.as_str()).cloned() else {
            return Ok(None);
        };
        if self.scope.locals.get(callee.id.as_str()).copied() != binding.value {
            return Ok(None);
        }
        let range = call.func.range();
        let mut synthesized = call.clone();
        *synthesized.func = name_expr(&binding.callee, range);
        synthesized.arguments.args = binding
            .positional
            .iter()
            .map(|hidden| name_expr(hidden, range))
            .chain(call.arguments.args.iter().cloned())
            .collect();
        let passed: HashSet<&str> = call
            .arguments
            .keywords
            .iter()
            .filter_map(|keyword| keyword.arg.as_ref().map(ruff_python_ast::Identifier::as_str))
            .collect();
        synthesized.arguments.keywords = binding
            .keywords
            .iter()
            .filter(|(keyword, _)| !passed.contains(keyword.as_str()))
            .map(|(keyword, hidden)| ruff_python_ast::Keyword {
                range,
                node_index: ruff_python_ast::AtomicNodeIndex::default(),
                arg: Some(ruff_python_ast::Identifier::new(keyword.as_str(), range)),
                value: name_expr(hidden, range),
            })
            .chain(call.arguments.keywords.iter().cloned())
            .collect();
        self.call_expression_with_hint(&synthesized, body, type_hint).map(Some)
    }
}
