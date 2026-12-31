// Functions and classes generic over a `TypeVarTuple`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `*Ts` stands for any number of types, and a Rust function has a fixed number
// of parameters. A function with one is therefore written once per number of
// items it is called with, each still generic over the type of every item:
//
//     def flip[A, *Ts](first: A, *rest: *Ts) -> tuple[*Ts, A]:
//         return (*rest, first)
//
// called as `flip(1, "a", 2.5)` is
//
//     def flip[A, Ts__0, Ts__1](first: A, rest__0: Ts__0, rest__1: Ts__1) -> tuple[Ts__0, Ts__1, A]:
//         rest = (rest__0, rest__1)
//         return (*rest, first)
//
// A class is written once: its values are stored and compared by their type. In
// it `Ts` is an ordinary type parameter, which stands for the tuple, so
// `Row[int, str]` is `Row[tuple[int, str]]`. A parameter `*cells: *Ts` of its
// methods takes the tuple, and a call makes it. A method is written per number
// of items as a function is, for what only the items' types tell.

/// Between the name of a function and the numbers of items of its form.
const ITEMS: &str = "__smelt_items_";

/// Whether the function lowered as `instance` is `name`, or a form of it.
fn is_instance_of(instance: &str, name: &str) -> bool {
    instance.split_once(ITEMS).map_or(instance, |(function, _)| function) == name
}

/// Where the `TypeVarTuple` of a class is among its type parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TupleClass {
    /// Its name.
    param: String,
    /// How many type parameters stand before it.
    before: usize,
    /// How many stand after it.
    after: usize,
}

/// The type that `*T` or `Unpack[T]` unpacks.
fn unpacked(annotation: &Expr) -> Option<&Expr> {
    match annotation {
        Expr::Starred(starred) => Some(&starred.value),
        Expr::Subscript(subscript) if expr_type_name(&subscript.value) == Some("Unpack") => Some(&subscript.slice),
        _ => None,
    }
}

/// Whether `annotation` is `*Ts` for the `TypeVarTuple` `param`.
fn unpacks(annotation: &Expr, param: &str) -> bool {
    matches!(unpacked(annotation), Some(Expr::Name(name)) if name.id.as_str() == param)
}

/// The types that `tuple[..]` lists. `None` for `tuple[int, ...]` and for
/// anything else.
fn listed_items(annotation: &Expr) -> Option<Vec<Expr>> {
    let Expr::Subscript(subscript) = annotation else {
        return None;
    };
    if !matches!(expr_type_name(&subscript.value), Some("tuple" | "Tuple")) {
        return None;
    }
    let items = match subscript.slice.as_ref() {
        Expr::Tuple(tuple) => tuple.elts.clone(),
        single => vec![single.clone()],
    };
    (!items.iter().any(Expr::is_ellipsis_literal_expr)).then_some(items)
}

/// The arguments of a subscript, one or several.
fn subscript_items(slice: &mut Expr) -> &mut [Expr] {
    match slice {
        Expr::Tuple(tuple) => tuple.elts.as_mut_slice(),
        single => std::slice::from_mut(single),
    }
}

/// The names in `module` that `TypeVarTuple("Ts")` declares.
fn declared_tuple_params(module: &ModModule) -> std::collections::BTreeSet<String> {
    let names = module.body.iter().filter_map(|stmt| match (type_param_declaration_name(stmt), stmt) {
        (Some(name), Stmt::Assign(assign)) => matches!(assign.value.as_ref(), Expr::Call(call) if expr_type_name(&call.func) == Some("TypeVarTuple")).then(|| name.to_owned()),
        _ => None,
    });
    names.collect()
}

/// Writes a type parameter list with each `TypeVarTuple` as `replace` says.
fn replace_tuple_params(params: &mut ruff_python_ast::TypeParams, replace: impl Fn(&ruff_python_ast::TypeParamTypeVarTuple) -> Vec<ruff_python_ast::TypeParam>) {
    let written = std::mem::take(&mut params.type_params);
    params.type_params = written
        .into_iter()
        .flat_map(|param| match param {
            ruff_python_ast::TypeParam::TypeVarTuple(tuple) => replace(&tuple),
            other => vec![other],
        })
        .collect();
}

/// The type parameter `name`, written at `range`.
fn plain_type_param(name: &str, default: Option<Box<Expr>>, range: TextRange) -> ruff_python_ast::TypeParam {
    ruff_python_ast::TypeParam::TypeVar(ruff_python_ast::TypeParamTypeVar {
        range,
        node_index: ruff_python_ast::AtomicNodeIndex::NONE,
        name: ruff_python_ast::Identifier::new(name, range),
        bound: None,
        default,
    })
}

/// Make each item that the `*args` of `function` takes a parameter, when its
/// annotation says how many there are: `*args: *tuple[int, str]`.
fn split_rest(function: &mut StmtFunctionDef) {
    let Some(rest) = function.parameters.vararg.as_deref() else {
        return;
    };
    let Some(items) = rest.annotation.as_deref().and_then(unpacked).and_then(listed_items).filter(|items| items.iter().all(|item| unpacked(item).is_none())) else {
        return;
    };
    let name = rest.name.to_string();
    let range = rest.range;
    let parameters = function.parameters.as_mut();
    parameters.vararg = None;
    if !items.is_empty() {
        // An item after them says that they are given.
        for param in parameters.posonlyargs.iter_mut().chain(&mut parameters.args) {
            param.default = None;
        }
    }
    let names = (0..items.len()).map(|index| format!("{name}__{index}")).collect::<Vec<_>>();
    parameters.args.extend(names.iter().zip(items).map(|(item, annotation)| positional_parameter(item, annotation)));
    // One name still needs its comma: `(rest__0,)`.
    let comma = if names.is_empty() { "" } else { "," };
    let held = synthesized_statements(&format!("{name} = ({}{comma})", names.join(", ")), range);
    let body = std::mem::take(&mut function.body);
    function.body = held.into_iter().chain(body).collect();
}

/// Writes the types that type parameters stand for.
#[derive(Default)]
struct ItemTypes {
    /// The items of each `TypeVarTuple`.
    items: std::collections::BTreeMap<String, Vec<Expr>>,
    /// The type of each other type parameter.
    single: std::collections::BTreeMap<String, Expr>,
}

/// A type alias generic over a `TypeVarTuple`: `type Handler[*Ts] = ..`.
#[derive(Debug, Clone)]
struct TupleAlias {
    /// Its type parameters.
    params: Vec<String>,
    /// Where the `TypeVarTuple` is among them.
    tuple: TupleClass,
    /// What it stands for.
    value: Expr,
}

impl TupleAlias {
    /// The type the alias is for the arguments `slice`.
    fn at(&self, slice: &Expr) -> Option<Expr> {
        let mut written = slice.clone();
        let items = subscript_items(&mut written);
        let given = if matches!(items, [Expr::Tuple(tuple)] if tuple.elts.is_empty()) { &mut [][..] } else { items };
        let end = given.len().checked_sub(self.tuple.after)?;
        let mut types = ItemTypes::default();
        types.items.insert(self.tuple.param.clone(), given.get(self.tuple.before..end)?.to_vec());
        let others = self.params.iter().filter(|name| **name != self.tuple.param);
        types.single = others.cloned().zip(given.get(..self.tuple.before)?.iter().chain(given.get(end..)?).cloned()).collect();
        let mut named = self.value.clone();
        ruff_python_ast::visitor::transformer::Transformer::visit_expr(&types, &mut named);
        Some(named)
    }
}

impl ItemTypes {
    /// `items` with each `*Ts` replaced by the types it stands for, which are
    /// written as they are to be, and the others rewritten.
    fn spliced(&self, items: &[Expr]) -> Vec<Expr> {
        let mut all = Vec::with_capacity(items.len());
        for item in items {
            if let Some(Expr::Name(name)) = unpacked(item)
                && let Some(types) = self.items.get(name.id.as_str())
            {
                all.extend(types.iter().cloned());
            } else {
                let mut other = item.clone();
                ruff_python_ast::visitor::transformer::Transformer::visit_expr(self, &mut other);
                all.push(other);
            }
        }
        all
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for ItemTypes {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        if let Stmt::FunctionDef(function) = stmt {
            split_rest(function);
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        match expr {
            Expr::Tuple(tuple) => tuple.elts = self.spliced(&tuple.elts),
            Expr::List(list) => list.elts = self.spliced(&list.elts),
            Expr::Subscript(subscript) if unpacked(&subscript.slice).is_some() => {
                let elts = self.spliced(std::slice::from_ref(&subscript.slice));
                let range = subscript.slice.range();
                *subscript.slice = Expr::Tuple(ruff_python_ast::ExprTuple { node_index: ruff_python_ast::AtomicNodeIndex::NONE, range, elts, ctx: ruff_python_ast::ExprContext::Load, parenthesized: false });
            }
            // The tuple itself: of a class, or of `*args: *Ts`.
            Expr::Name(name) => {
                if let Some(items) = self.items.get(name.id.as_str())
                    && let Some(tuple) = tuple_annotation(items.clone(), name.range)
                {
                    *expr = tuple;
                } else if let Some(ty) = self.single.get(name.id.as_str()) {
                    *expr = ty.clone();
                }
            }
            _ => ruff_python_ast::visitor::transformer::walk_expr(self, expr),
        }
    }
}

/// Rewrites the classes generic over a `TypeVarTuple`, and what names them.
struct TupleClasses<'a> {
    /// Those classes.
    classes: &'a std::collections::BTreeMap<String, TupleClass>,
    /// The aliases generic over one.
    aliases: &'a std::collections::BTreeMap<String, TupleAlias>,
    /// The `TypeVarTuple` of the class being rewritten.
    param: Option<&'a str>,
}

impl TupleClasses<'_> {
    /// Whether `annotation` is the `*Ts` of the class.
    fn is_own(&self, annotation: &Expr) -> bool {
        self.param.is_some_and(|param| unpacks(annotation, param))
    }

    /// `Row[int, str]` as `Row[tuple[int, str]]`.
    fn group(&self, slice: &mut Expr, class: &TupleClass) {
        let range = slice.range();
        let items = subscript_items(slice);
        let Some(end) = items.len().checked_sub(class.after).filter(|end| *end >= class.before) else {
            return;
        };
        let (Some(first), Some(own), Some(last)) = (items.get(..class.before), items.get(class.before..end), items.get(end..)) else {
            return;
        };
        let grouped = match own {
            [single] if self.is_own(single) => unpacked(single).cloned(),
            _ => tuple_annotation(own.to_vec(), range),
        };
        let mut elts = first.iter().cloned().chain(grouped).chain(last.iter().cloned()).collect::<Vec<_>>();
        *slice = if elts.len() == 1 && let Some(single) = elts.pop() {
            single
        } else {
            Expr::Tuple(ruff_python_ast::ExprTuple { node_index: ruff_python_ast::AtomicNodeIndex::NONE, range, elts, ctx: ruff_python_ast::ExprContext::Load, parenthesized: false })
        };
    }

    /// Make `*cells: *Ts` a parameter that takes the tuple.
    fn pack_rest(&self, function: &mut StmtFunctionDef) {
        if !function.parameters.vararg.as_deref().and_then(|rest| rest.annotation.as_deref()).is_some_and(|annotation| self.is_own(annotation)) {
            return;
        }
        let Some(rest) = function.parameters.vararg.take() else {
            return;
        };
        let packed = format!("{PACKED_TUPLE}{}", rest.name);
        function.parameters.args.push(positional_parameter(&packed, name_expr(self.param.unwrap_or_default(), rest.range)));
        let renamed = Renamed { from: rest.name.as_str(), to: &packed };
        for stmt in &mut function.body {
            ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&renamed, stmt);
        }
    }
}

/// Gives a local another name.
struct Renamed<'a> {
    /// Its name.
    from: &'a str,
    /// The other one.
    to: &'a str,
}

impl ruff_python_ast::visitor::transformer::Transformer for Renamed<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        if let Expr::Name(name) = expr
            && name.id.as_str() == self.from
        {
            name.id = self.to.into();
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
    }
}

impl ruff_python_ast::visitor::transformer::Transformer for TupleClasses<'_> {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        if let Stmt::FunctionDef(function) = stmt {
            self.pack_rest(function);
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        if let Expr::Subscript(subscript) = expr
            && let Some(named) = dotted_name(&subscript.value).and_then(|name| self.aliases.get(&name)?.at(&subscript.slice))
        {
            *expr = named;
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
        let Expr::Subscript(subscript) = expr else {
            return;
        };
        if let Some(class) = dotted_name(&subscript.value).and_then(|name| self.classes.get(&name)) {
            self.group(&mut subscript.slice, class);
            return;
        }
        let own = |item: &Expr| unpacked(item).filter(|_| self.is_own(item)).cloned();
        match expr_type_name(&subscript.value) {
            // `tuple[*Ts]` is the type parameter.
            Some("tuple" | "Tuple") => {
                if let [single] = subscript_items(&mut subscript.slice)
                    && let Some(param) = own(single)
                {
                    *expr = param;
                }
            }
            Some("Callable") => {
                if let Some(Expr::List(takes)) = subscript_items(&mut subscript.slice).first_mut() {
                    for item in &mut takes.elts {
                        *item = own(item).unwrap_or_else(|| item.clone());
                    }
                }
            }
            Some("Generic" | "Protocol") => {
                for item in subscript_items(&mut subscript.slice) {
                    *item = own(item).unwrap_or_else(|| item.clone());
                }
            }
            _ => {}
        }
    }
}

/// Splits each `*args: *tuple[int, str]`, and makes `*args: *tuple[int, ...]`
/// the `*args: int` it is.
struct SplitRests;

impl ruff_python_ast::visitor::transformer::Transformer for SplitRests {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        ruff_python_ast::visitor::transformer::walk_stmt(self, stmt);
        let Stmt::FunctionDef(function) = stmt else {
            return;
        };
        split_rest(function);
        if let Some(rest) = function.parameters.vararg.as_deref_mut()
            && let Some(Expr::Subscript(subscript)) = rest.annotation.as_deref().and_then(unpacked)
            && let Expr::Tuple(tuple) = subscript.slice.as_ref()
            && let [item, Expr::EllipsisLiteral(_)] = tuple.elts.as_slice()
        {
            rest.annotation = Some(Box::new(item.clone()));
        }
    }
}

/// Whether `module` unpacks a type in an annotation.
fn unpacks_types(module: &ModModule) -> bool {
    /// Looks for one.
    struct Unpacks(bool);
    impl<'a> ruff_python_ast::visitor::Visitor<'a> for Unpacks {
        fn visit_annotation(&mut self, annotation: &'a Expr) {
            self.0 = self.0 || ruff_python_ast::helpers::any_over_expr(annotation, |part| unpacked(part).is_some());
        }

        fn visit_type_param(&mut self, param: &'a ruff_python_ast::TypeParam) {
            self.0 = self.0 || matches!(param, ruff_python_ast::TypeParam::TypeVarTuple(_));
        }
    }
    let mut found = Unpacks(false);
    ruff_python_ast::visitor::Visitor::visit_body(&mut found, &module.body);
    found.0
}

impl ModuleBuilder<'_> {
    /// Where the `TypeVarTuple` of `class` is, when it has one.
    fn tuple_class_of(&self, class: &StmtClassDef) -> Option<TupleClass> {
        let place = |names: Vec<String>, param: &str| {
            let before = names.iter().position(|name| name == param)?;
            let after = names.len().checked_sub(before)?.checked_sub(1)?;
            Some(TupleClass { param: param.to_owned(), before, after })
        };
        if let Some(params) = class.type_params.as_deref() {
            let own = params.iter().find(|param| matches!(param, ruff_python_ast::TypeParam::TypeVarTuple(_)))?;
            return place(Self::declared_type_param_names(Some(params)), own.name().as_str());
        }
        let bases = class.arguments.iter().flat_map(|arguments| &arguments.args).filter_map(Expr::as_subscript_expr);
        let is_marker = |base: &&ruff_python_ast::ExprSubscript| matches!(expr_type_name(&base.value), Some("Generic" | "Protocol"));
        let sources = bases.clone().find(is_marker).map_or_else(|| bases.collect::<Vec<_>>(), |marker| vec![marker]);
        let mentioned = |param: &&String| sources.iter().any(|base| mentions_one_of(&base.slice, [param.as_str()]));
        let param = self.tuple_params.iter().find(mentioned)?;
        let mut names = Vec::new();
        for base in sources {
            self.collect_alias_params(&base.slice, &mut names);
        }
        place(names, param)
    }

    /// The alias generic over a `TypeVarTuple` that `stmt` declares.
    fn tuple_alias_of(&self, stmt: &Stmt) -> Option<(String, TupleAlias)> {
        let (name, params, value) = match stmt {
            Stmt::TypeAlias(alias) => (alias.name.as_ref(), Self::declared_type_param_names(alias.type_params.as_deref()), alias.value.as_ref()),
            Stmt::Assign(assign) if assign.value.is_subscript_expr() => {
                let [target] = assign.targets.as_slice() else {
                    return None;
                };
                let mut params = Vec::new();
                self.collect_alias_params(&assign.value, &mut params);
                (target, params, assign.value.as_ref())
            }
            _ => return None,
        };
        let is_tuple = |param: &String| match stmt {
            Stmt::TypeAlias(alias) => alias.type_params.iter().flat_map(|declared| declared.iter()).any(|own| matches!(own, ruff_python_ast::TypeParam::TypeVarTuple(_)) && own.name().as_str() == param),
            _ => self.tuple_params.contains(param),
        };
        let before = params.iter().position(is_tuple)?;
        let tuple = TupleClass { param: params.get(before)?.clone(), before, after: params.len().checked_sub(before)?.checked_sub(1)? };
        Some((dotted_name(name)?, TupleAlias { params, tuple, value: value.clone() }))
    }

    /// `module` with the classes generic over a `TypeVarTuple` rewritten and
    /// each `*args` of known items split, or `None` when it unpacks no type.
    fn with_tuple_classes_written(&mut self, module: &ModModule) -> Option<ModModule> {
        use ruff_python_ast::visitor::transformer::Transformer as _;
        self.tuple_params.extend(declared_tuple_params(module));
        let declared = module.body.iter().filter_map(type_param_declaration_name).map(str::to_owned).chain(self.tuple_params.iter().cloned()).collect::<Vec<_>>();
        for name in declared {
            if !self.type_param_names.contains(&name) {
                self.type_param_names.push(name);
            }
        }
        if self.tuple_classes.is_empty() && self.tuple_aliases.is_empty() && self.tuple_params.is_empty() && !unpacks_types(module) {
            return None;
        }
        for stmt in &module.body {
            if let Stmt::ClassDef(class) = stmt
                && let Some(known) = self.tuple_class_of(class)
            {
                self.tuple_classes.insert(class.name.to_string(), known);
            }
        }
        let mut rewritten = module.clone();
        let mut aliased = HashSet::new();
        for stmt in &module.body {
            if let Some((name, alias)) = self.tuple_alias_of(stmt) {
                self.tuple_aliases.insert(name, alias);
                aliased.insert(stmt.range());
            }
        }
        rewritten.body.retain(|stmt| !aliased.contains(&stmt.range()));
        for stmt in &mut rewritten.body {
            QuotedAnnotations.visit_stmt(stmt);
            let own = match stmt {
                Stmt::ClassDef(class) => self.tuple_classes.get(class.name.as_str()),
                _ => None,
            };
            TupleClasses { classes: &self.tuple_classes, aliases: &self.tuple_aliases, param: own.map(|class| class.param.as_str()) }.visit_stmt(stmt);
            if let Stmt::ClassDef(class) = stmt
                && let Some(params) = class.type_params.as_deref_mut()
            {
                let plain = |tuple: &ruff_python_ast::TypeParamTypeVarTuple| {
                    let default = tuple.default.as_deref().map(|written| Box::new(unpacked(written).unwrap_or(written).clone()));
                    vec![plain_type_param(tuple.name.as_str(), default, tuple.range)]
                };
                replace_tuple_params(params, plain);
            }
            SplitRests.visit_stmt(stmt);
        }
        Some(rewritten)
    }

    /// `module` without the methods whose types name the items of their class's
    /// `TypeVarTuple` one by one: they run only as their forms. `None` when it
    /// has none.
    fn without_item_methods(&mut self, module: &ModModule) -> Option<ModModule> {
        let needs_items = |method: &StmtFunctionDef, param: &str| {
            let annotations = method.parameters.iter().filter_map(|given| given.annotation()).chain(method.returns.as_deref());
            annotations.into_iter().any(|annotation| ruff_python_ast::helpers::any_over_expr(annotation, |part| unpacks(part, param)))
        };
        let mut dropped = Vec::new();
        let mut moved = std::collections::BTreeMap::new();
        for class in module.body.iter().filter_map(Stmt::as_class_def_stmt) {
            let Some(known) = self.tuple_classes.get(class.name.as_str()) else {
                continue;
            };
            for method in class.body.iter().filter_map(Stmt::as_function_def_stmt).filter(|method| needs_items(method, &known.param)) {
                if let Some(function) = self.function_of_method(class.name.as_str(), method.name.as_str()) {
                    dropped.push((method.range, function));
                    moved.entry(class.name.to_string()).or_insert_with(Vec::new).push(method.name.to_string());
                }
            }
        }
        if dropped.is_empty() {
            return None;
        }
        for (_, function) in &dropped {
            self.declare_tuple_function(function);
        }
        for (class, methods) in &moved {
            self.without_built_methods(class, methods);
        }
        let mut kept = module.clone();
        for class in kept.body.iter_mut().filter_map(Stmt::as_class_def_stmt_mut) {
            class.body.retain(|stmt| !dropped.iter().any(|(range, _)| *range == stmt.range()));
        }
        Some(kept)
    }

    /// The `TypeVarTuple`s that `function` is generic over, in order.
    fn tuple_params_of(&self, function: &StmtFunctionDef) -> Vec<String> {
        let own = function.type_params.iter().flat_map(|params| params.iter()).filter(|param| matches!(param, ruff_python_ast::TypeParam::TypeVarTuple(_))).map(|param| param.name().to_string());
        let mut names = own.collect::<Vec<_>>();
        if !self.tuple_params.is_empty() {
            let annotations = function.parameters.iter().filter_map(|param| param.annotation()).chain(function.returns.as_deref()).collect::<Vec<_>>();
            let is_named = |param: &&String| annotations.iter().any(|annotation| mentions_one_of(annotation, [param.as_str()]));
            let module = self.tuple_params.iter().filter(is_named).filter(|param| !names.contains(param)).cloned().collect::<Vec<_>>();
            names.extend(module);
        }
        names
    }

    /// Record that `function` runs only as its forms, when it is generic over a
    /// `TypeVarTuple`.
    fn declare_tuple_function(&mut self, function: &StmtFunctionDef) -> bool {
        let params = self.tuple_params_of(function);
        let Some(param) = params.first() else {
            return false;
        };
        let error = SmeltError::type_constraint(self.span(function.range), format!("how many types `*{param}` stands for is only known where '{}' is called", function.name));
        self.lowered_per_call.insert(function.name.to_string(), error);
        true
    }

    /// `function` for `counts` items of each of its `TypeVarTuple`s.
    fn with_item_count(&self, function: &StmtFunctionDef, counts: &[usize]) -> StmtFunctionDef {
        let params = self.tuple_params_of(function);
        let names = params.iter().zip(counts).map(|(param, count)| (param.clone(), (0..*count).map(|index| format!("{param}__{index}")).collect::<Vec<_>>())).collect::<std::collections::BTreeMap<_, _>>();
        let mut form = function.clone();
        let suffix = counts.iter().map(usize::to_string).collect::<Vec<_>>().join("_");
        form.name.id = format!("{}{ITEMS}{suffix}", function.name).into();
        let plain = |name: &String| plain_type_param(name, None, function.range);
        let mut declared = form.type_params.take().map_or_else(Vec::new, |own| own.type_params.into_iter().collect());
        declared.retain(|param| !names.contains_key(param.name().as_str()));
        declared.extend(names.values().flatten().map(plain));
        form.type_params = (!declared.is_empty()).then(|| Box::new(ruff_python_ast::TypeParams { range: function.range, node_index: ruff_python_ast::AtomicNodeIndex::NONE, type_params: declared.into_iter().collect() }));
        let mut stmt = Stmt::FunctionDef(form);
        ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&QuotedAnnotations, &mut stmt);
        let items = names.into_iter().map(|(param, items)| (param, items.iter().map(|item| name_expr(item, function.range)).collect())).collect();
        ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&ItemTypes { items, ..ItemTypes::default() }, &mut stmt);
        match stmt {
            Stmt::FunctionDef(written) => written,
            _ => function.clone(),
        }
    }

    /// The function `described` for the numbers of items `counts`, as
    /// [`ITEMS`] separates them in a name.
    fn form_of_name(&mut self, described: &str, counts: &str) -> Option<StmtFunctionDef> {
        let numbers = counts.split('_').map(str::parse).collect::<Result<Vec<usize>, _>>().ok()?;
        let function = self.definition(described)?;
        Some(self.with_item_count(&function, &numbers))
    }

    /// How many items `param` stands for where a value of type `ty` is given for
    /// `annotation`.
    fn item_count(&mut self, annotation: &Expr, ty: TypeId, param: &str) -> Option<usize> {
        let present = match self.ctx.krate.types.get(ty)? {
            Type::Optional(inner, _) => *inner,
            _ => ty,
        };
        match annotation {
            Expr::Name(name) if name.id.as_str() == param => match self.ctx.krate.types.get(present)? {
                Type::Tuple(items) => Some(items.len()),
                _ => None,
            },
            Expr::BinOp(union) => self.item_count(&union.left, present, param).or_else(|| self.item_count(&union.right, present, param)),
            Expr::Subscript(subscript) => {
                if let Some((Expr::List(takes), answers)) = callable_parts(annotation) {
                    let callable = self.callable_type(present)?;
                    let (params, returned) = (callable.params.clone(), callable.return_ty);
                    return self.item_count_in(&takes.elts, &params, param).or_else(|| self.item_count(answers, returned, param));
                }
                let kind = self.ctx.krate.types.get(present)?;
                let given = if matches!(kind, Type::Class { .. }) {
                    // The arguments of the base that the annotation names.
                    let class = self.intern_name(&dotted_name(&subscript.value)?);
                    self.arguments_at(present, class)?
                } else {
                    kind.children().collect::<Vec<_>>()
                };
                match subscript.slice.as_ref() {
                    Expr::Tuple(tuple) => self.item_count_in(&tuple.elts, &given, param),
                    single => self.item_count_in(std::slice::from_ref(single), &given, param),
                }
            }
            _ => None,
        }
    }

    /// [`Self::item_count`] where values of the types `given` are given for the
    /// list `items`.
    fn item_count_in(&mut self, items: &[Expr], given: &[TypeId], param: &str) -> Option<usize> {
        if items.iter().any(|item| unpacks(item, param)) {
            return given.len().checked_sub(items.len().checked_sub(1)?);
        }
        items.iter().zip(given).find_map(|(item, inner)| self.item_count(item, *inner, param))
    }

    /// How many items `param` of `function` stands for at `call`.
    fn items_at_call(&mut self, function: &StmtFunctionDef, call: &ruff_python_ast::ExprCall, param: &str, body: &mut Body) -> Option<usize> {
        if call.arguments.args.iter().any(Expr::is_starred_expr) {
            return None;
        }
        if let Some(rest) = function.parameters.vararg.as_deref().and_then(|rest| rest.annotation.as_deref()).and_then(unpacked) {
            let given = call.arguments.args.len().saturating_sub(positional_parameters(&function.parameters));
            if matches!(rest, Expr::Name(name) if name.id.as_str() == param) {
                return Some(given);
            }
            if let Some(items) = listed_items(rest).filter(|items| items.iter().any(|item| unpacks(item, param))) {
                return given.checked_sub(items.len().checked_sub(1)?);
            }
        }
        let mut given = given_arguments(function, call)?;
        given.retain(|argument| mentions_one_of(&argument.annotation, [param]));
        // A callable may take more than it is called with.
        given.sort_by_key(|argument| callable_parts(&argument.annotation).is_some());
        given.iter().find_map(|argument| match (&argument.value, callable_parts(&argument.annotation)) {
            (Expr::Lambda(lambda), Some((Expr::List(asked), _))) if asked.elts.iter().any(|item| unpacks(item, param)) => {
                let taken = lambda.parameters.as_deref().map_or(0, positional_parameters);
                taken.checked_sub(asked.elts.len().checked_sub(1)?)
            }
            _ => {
                let ty = self.argument_type(argument, body)?;
                self.item_count(&argument.annotation, ty, param)
            }
        })
    }

    /// `call` of a function or method generic over a `TypeVarTuple`, as the call
    /// of its form for the items given here. `None` when it is not one, or when
    /// a method is called where the items are not known.
    fn call_with_items(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Result<Option<PackedCall>, SmeltError> {
        let is_generic = |this: &Self, function: &StmtFunctionDef| !this.tuple_params_of(function).is_empty();
        let named = self.called_function(call).filter(|function| is_generic(self, function));
        let (function, direct, is_method) = if let Some(function) = named {
            (StmtFunctionDef::clone(&function), call.clone(), false)
        } else {
            match self.called_method(call, body).filter(|(method, _)| is_generic(self, method)) {
                Some((method, direct)) => (method, direct, true),
                None => return Ok(None),
            }
        };
        let mut counts = Vec::new();
        for param in self.tuple_params_of(&function) {
            match self.items_at_call(&function, &direct, &param, body) {
                Some(count) => counts.push(count),
                None if is_method => {
                    self.record_uncopied_call(function.name.as_str());
                    return Ok(None);
                }
                None => return Err(SmeltError::type_constraint(self.span(call.range()), format!("nothing in this call of '{}' says how many types `*{param}` stands for", function.name))),
            }
        }
        let form = self.with_item_count(&function, &counts);
        let positional = form.parameters.posonlyargs.iter().chain(&form.parameters.args).map(|param| param.name().to_string()).collect::<Vec<_>>();
        let packed = self.packed_member_call(&direct, &positional, &[], body)?;
        let PackedCall { call: given, held } = packed.unwrap_or(PackedCall { call: direct, held: None });
        let unpacking = if is_method { self.unpacking_form_call(&function, &given, body) } else { None };
        let mut rewritten = unpacking.unwrap_or(given);
        if self.is_open_function(&form)
            && let Some(copied) = self.call_of_copy(&form, &rewritten, body)?
        {
            return Ok(Some(PackedCall { call: copied, held }));
        }
        let name = match self.function_instance(&form, &CallSolution::default()) {
            Ok(name) => name,
            // Some code needs the types of the items: the form is then written
            // for each list of them.
            Err(error) => {
                self.concrete_forms.insert(form.name.to_string());
                return self.call_of_copy(&form, &rewritten, body)?.map_or(Err(error), |copied| Ok(Some(PackedCall { call: copied, held })));
            }
        };
        rewritten.func = Box::new(name_expr(&name, call.func.range()));
        Ok(Some(PackedCall { call: rewritten, held }))
    }

    /// `call` of the method `function` of a class generic over a `TypeVarTuple`,
    /// with its instance as the first argument, with each callable that the
    /// method takes as one of a tuple unpacking it.
    fn unpacking_form_call(&mut self, function: &StmtFunctionDef, call: &ruff_python_ast::ExprCall, body: &mut Body) -> Option<ruff_python_ast::ExprCall> {
        let given = given_arguments(function, call)?;
        let receiver = given.first()?;
        let supplied = self.argument_type(receiver, body)?;
        let params = self.function_type_param_names(function);
        let written = function.parameters.iter().filter_map(|param| Some((param.name().to_string(), param.annotation()?.clone()))).collect::<Vec<_>>();
        let declared = self.with_type_params(params.clone(), |this| written.into_iter().map(|(name, annotation)| Some((name, this.annotation_to_hir(&annotation).ok()?))).collect::<Option<Vec<_>>>())?;
        let mut evidence = Instantiation::new(params.iter().map(|name| self.intern_name(name)).collect());
        self.collect_type_evidence(declared.first()?.1, supplied, EvidencePosition::Lower, &mut evidence);
        self.solve_type_evidence(&mut evidence);
        let expected = declared.iter().map(|(_, ty)| self.instantiate(*ty, &evidence)).collect::<Vec<_>>();
        self.unpacking_call(call, &declared, &expected, body)
    }

    /// The type of `expr`, when it is a tuple or a class's `TypeVarTuple`.
    fn unpacked_type(&mut self, expr: &Expr, body: &mut Body) -> Option<TypeId> {
        let ty = match self.static_receiver_type(expr, body) {
            Some(known) if expr.is_name_expr() => known,
            _ => self.argument_type(&GivenArgument { name: String::new(), annotation: expr.clone(), declared: None, value: expr.clone(), is_rest: false }, body)?,
        };
        let is_known = match self.ctx.krate.types.get(ty)? {
            Type::Tuple(_) => true,
            Type::TypeParam { name } => self.is_tuple_param(*name),
            _ => false,
        };
        is_known.then_some(ty)
    }

    /// Whether `name` is the `TypeVarTuple` of a class.
    fn is_tuple_param(&self, name: Symbol) -> bool {
        self.ctx.krate.symbols.get(name).is_some_and(|written| self.tuple_classes.values().any(|class| class.param == written))
    }

    /// Whether one of `values` unpacks a tuple of known items.
    fn unpacks_known_items(&mut self, values: &[Expr], body: &mut Body) -> bool {
        values.iter().any(|value| matches!(value, Expr::Starred(starred) if self.unpacked_type(&starred.value, body).is_some()))
    }

    /// `values` with the items of each `*value` that is a tuple, evaluated once
    /// and in order: in `held`, in `block`. `slots` are the types that the
    /// callee takes: one of the tuple's own type takes it whole.
    fn unpacked_values(
        &mut self,
        values: &[Expr],
        slots: &[TypeId],
        (held, block): (&mut Vec<String>, smelt_hir::BlockId),
        body: &mut Body,
    ) -> Result<Option<Vec<Expr>>, SmeltError> {
        let mut types = Vec::with_capacity(values.len());
        for value in values {
            types.push(match value {
                Expr::Starred(starred) => self.unpacked_type(&starred.value, body),
                _ => None,
            });
        }
        if types.iter().all(Option::is_none) {
            return Ok(None);
        }
        let is_held = self.held_before_unpacking(values, &types);
        let mut all = Vec::with_capacity(values.len());
        for ((value, ty), holds) in values.iter().zip(types).zip(is_held) {
            let mut inner = match (value, ty) {
                (Expr::Starred(starred), Some(_)) => Expr::clone(&starred.value),
                _ => value.clone(),
            };
            if holds {
                let slot = slots.get(all.len()).copied().filter(|slot| ty.is_none() && !inner.is_starred_expr() && !self.holds_free_type_param(*slot));
                self.hold_in_place(&mut inner, (&mut *held, block), slot, body)?;
            }
            let count = match ty.and_then(|known| self.ctx.krate.types.get(known)) {
                Some(Type::Tuple(items)) if slots.get(all.len()).copied() != ty => items.len(),
                _ => {
                    all.push(inner);
                    continue;
                }
            };
            for item in 0..count {
                let mut read = synthesized_expression(&format!("t[{item}]"), value.range());
                if let Some(Expr::Subscript(subscript)) = &mut read {
                    *subscript.value = inner.clone();
                }
                all.extend(read);
            }
        }
        Ok(Some(all))
    }

    /// Which of `values` are held before the call or the display is made: a
    /// tuple of known items (`types`) that is not a name, which each item reads,
    /// and what may not be evaluated after a later one that is held.
    fn held_before_unpacking(&self, values: &[Expr], types: &[Option<TypeId>]) -> Vec<bool> {
        let mut held = Vec::<&Expr>::new();
        let mut is_held = Vec::with_capacity(values.len());
        for (value, ty) in values.iter().zip(types).rev() {
            let read = match value {
                Expr::Starred(starred) if ty.is_some() => &starred.value,
                _ => value,
            };
            let is_unpacked = ty.is_some() && !read.is_name_expr();
            let holds = is_unpacked || !held.iter().all(|later| self.may_swap(read, later));
            if holds {
                held.push(read);
            }
            is_held.push(holds);
        }
        is_held.reverse();
        is_held
    }

    /// `call` with the items of each `*pair` it passes, or as the call of the
    /// form of a function generic over a `TypeVarTuple`.
    fn unpacked_call(&mut self, call: &ruff_python_ast::ExprCall, body: &mut Body, type_hint: Option<TypeId>) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        if !self.unpacks_known_items(&call.arguments.args, body) {
            let Some(rewritten) = self.call_with_items(call, body)? else {
                return Ok(None);
            };
            let result = self.call_expression_with_hint(&rewritten.call, body, type_hint)?;
            return Self::block_result(rewritten.held, result, body).map(Some);
        }
        let taken = self.taken_types(&call.func, body);
        let block = body.push_block(self.span(call.range()));
        let mut held = Vec::new();
        let Some(args) = self.unpacked_values(&call.arguments.args, &taken, (&mut held, block), body)? else {
            return Ok(None);
        };
        let mut spread = call.clone();
        spread.arguments.args = args.into();
        let result = self.call_expression_with_hint(&spread, body, type_hint)?;
        for name in &held {
            self.scope.locals.remove(name);
        }
        Self::block_result((!held.is_empty()).then_some(block), result, body).map(Some)
    }

    /// The types that a call of `callee` takes by position, as far as they are
    /// known before it is lowered.
    fn taken_types(&mut self, callee: &Expr, body: &Body) -> Vec<TypeId> {
        if let Some(callable) = self.static_receiver_type(callee, body).and_then(|ty| self.callable_type(ty)) {
            return callable.params.clone();
        }
        let (item, is_bound) = match callee {
            Expr::Name(name) if !self.scope.locals.contains_key(name.id.as_str()) => (self.items.get(name.id.as_str()).copied(), false),
            Expr::Attribute(member) => {
                let found = self.static_receiver_type(&member.value, body).and_then(|ty| self.class_method_dispatch(ty, member.attr.as_str()));
                (found.as_ref().map(|dispatch| dispatch.item), found.is_some_and(|dispatch| !dispatch.receiver_free))
            }
            _ => (None, false),
        };
        self.parameter_types(MemberCallee { item, label: "", is_bound, receiver: None })
    }

    /// The display that `written` makes of the items `places` of the tuple
    /// `source`, which is evaluated once.
    fn tuple_reads(&mut self, source: smelt_hir::ExprId, places: Vec<usize>, written: impl FnOnce(Vec<Expr>) -> Expr, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let (ty, span) = (Self::expr_ty(body, source), Self::expr_span(body, source));
        let block = body.push_block(span);
        let local = body.push_local(LocalDecl { name: None, ty, mutable: false, span });
        let pat = body.push_pattern(HirPattern::Binding(local));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty, value: Some(source) });
        let name = format!("__smelt_held_{}", local.0);
        self.scope.locals.insert(name.clone(), local);
        let range = TextRange::new(span.start.into(), span.end.into());
        let reads = places.into_iter().filter_map(|index| synthesized_expression(&format!("{name}[{index}]"), range)).collect();
        let result = self.expression(&written(reads), body);
        self.scope.locals.remove(&name);
        Self::block_result(Some(block), result?, body)
    }

    /// The display `(elts)` at `range`.
    fn tuple_display(elts: Vec<Expr>, range: TextRange) -> Expr {
        Expr::Tuple(ruff_python_ast::ExprTuple { node_index: ruff_python_ast::AtomicNodeIndex::NONE, range, elts, ctx: ruff_python_ast::ExprContext::Load, parenthesized: true })
    }

    /// The display that `written` makes of `values`, with the items of each
    /// tuple they unpack.
    fn unpacked_display(&mut self, values: &[Expr], written: impl FnOnce(Vec<Expr>) -> Expr, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let span = self.span(values.first().map_or_else(TextRange::default, Ranged::range));
        let block = body.push_block(span);
        let mut held = Vec::new();
        let items = self.unpacked_values(values, &[], (&mut held, block), body)?.unwrap_or_default();
        let result = self.expression_with_hint(&written(items), body, type_hint)?;
        for name in &held {
            self.scope.locals.remove(name);
        }
        Self::block_result((!held.is_empty()).then_some(block), result, body)
    }

    /// `(*pair, 3)`: the tuple of the items of each.
    fn unpacked_tuple(&mut self, tuple: &ruff_python_ast::ExprTuple, type_hint: Option<TypeId>, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let mut is_known = |this: &mut Self, item: &Expr| match item {
            Expr::Starred(starred) => this.unpacked_type(&starred.value, body).is_some_and(|ty| matches!(this.ctx.krate.types.get(ty), Some(Type::Tuple(_)))),
            _ => true,
        };
        // Only the run tells how many items it has: `(*items, 1)`.
        if !tuple.elts.iter().all(|item| is_known(self, item)) {
            let declared = type_hint.and_then(|slot| self.declared_tuple(slot));
            let slot = declared.map(|item| self.intern_type(Type::List(item)));
            let list = self.expression_with_hint(&Self::list_display(tuple.elts.clone(), tuple.range), body, slot)?;
            return Ok(self.tuple_of_items(list, body));
        }
        self.unpacked_display(&tuple.elts, |elts| Self::tuple_display(elts, tuple.range), type_hint, body)
    }
}
