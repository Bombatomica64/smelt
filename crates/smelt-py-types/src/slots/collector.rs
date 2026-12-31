//! Reads the places of a file and what each one is given.

use ruff_python_ast::visitor::{Visitor, walk_expr, walk_pattern, walk_stmt};
use ruff_python_ast::{
    ArgOrKeyword, ExceptHandler, Expr, ExprCall, ExprContext, Pattern, Stmt, StmtClassDef,
    StmtFunctionDef, TypeParams,
};
use ruff_text_size::Ranged;
use ty_python_semantic::ResolvedDefinition;
use ty_python_semantic::types::ide_support::call_signature_details;

use super::reader::{Reader, called_name};
use super::spelling::{Collection, container_arguments, is_abstract, value_step};
use super::{Class, Flow, Method, Node, Position, Slot, Source, item_of};

/// What is read of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// Its classes, its functions and what is annotated.
    Declarations,
    /// What each place is given.
    Values,
}

/// Reads the places of a file and what they are given.
pub(super) struct FlowCollector<'a, 'db> {
    /// The file.
    pub(super) reader: Reader<'a, 'db>,
    /// Its text.
    pub(super) text: &'a str,
    /// The class whose body is read.
    pub(super) class: Option<Position>,
    /// What is read of it.
    pub(super) step: Step,
    /// The graph.
    pub(super) flow: &'a mut Flow,
}

/// The arms of `annotation`: those of `A | B`, `Optional[A]`, `Union[A, B]`, and what
/// `Final[A]`, `ClassVar[A]` and `Annotated[A, ..]` qualify.
pub(super) fn annotation_arms(annotation: &Expr) -> Vec<&Expr> {
    match annotation {
        Expr::BinOp(either) => [&either.left, &either.right]
            .into_iter()
            .flat_map(|side| annotation_arms(side))
            .collect(),
        Expr::Subscript(subscript) => {
            let name = match subscript.value.as_ref() {
                Expr::Name(name) => name.id.as_str(),
                Expr::Attribute(attribute) => attribute.attr.as_str(),
                _ => "",
            };
            let written = match subscript.slice.as_ref() {
                Expr::Tuple(tuple) => tuple.elts.iter().collect(),
                one => vec![one],
            };
            match name {
                "Optional" | "Union" | "Final" | "ClassVar" => {
                    written.into_iter().flat_map(annotation_arms).collect()
                }
                "Annotated" => written
                    .into_iter()
                    .take(1)
                    .flat_map(annotation_arms)
                    .collect(),
                _ => vec![annotation],
            }
        }
        _ => vec![annotation],
    }
}

/// Whether `annotation` names an abstract collection.
pub(super) fn is_abstract_annotation(annotation: &Expr) -> bool {
    let named = match annotation {
        Expr::Subscript(subscript) => subscript.value.as_ref(),
        bare => bare,
    };
    match named {
        Expr::Name(name) => is_abstract(name.id.as_str()),
        Expr::Attribute(attribute) => is_abstract(attribute.attr.as_str()),
        _ => false,
    }
}

/// Finds what a function's own body does.
#[derive(Default)]
pub(super) struct OwnBody<'ast> {
    /// The values it returns.
    returned: Vec<&'ast Expr>,
    /// Whether it is a generator.
    yields: bool,
}

impl<'ast> Visitor<'ast> for OwnBody<'ast> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => {}
            Stmt::Return(given) => {
                self.returned.extend(given.value.as_deref());
                walk_stmt(self, stmt);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::Lambda(_) => {}
            Expr::Yield(_) | Expr::YieldFrom(_) => self.yields = true,
            _ => walk_expr(self, expr),
        }
    }
}

/// The key and the value of `entry`, a pair as it is written.
fn pair_of(entry: &Expr) -> Option<[&Expr; 2]> {
    match entry.as_tuple_expr()?.elts.as_slice() {
        [key, value] if !key.is_starred_expr() && !value.is_starred_expr() => Some([key, value]),
        _ => None,
    }
}

/// The parts of `value` that each of `targets` takes, when they are written out.
fn parts_beside<'ast>(targets: &[Expr], value: &'ast Expr) -> Option<&'ast [Expr]> {
    let (Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. })
    | Expr::List(ruff_python_ast::ExprList { elts, .. })) = value
    else {
        return None;
    };
    let is_paired =
        elts.len() == targets.len() && !elts.iter().chain(targets).any(Expr::is_starred_expr);
    is_paired.then_some(elts)
}

impl FlowCollector<'_, '_> {
    /// Record that the place at `position` is given `expr`.
    pub(super) fn give(&mut self, position: Position, expr: &Expr) {
        self.give_to(&(position, Vec::new()), expr);
    }

    /// Record that the place `node` is given `expr`.
    pub(super) fn give_to(&mut self, node: &Node, expr: &Expr) {
        let given = self.reader.sources(self.flow, expr);
        self.flow.node(node.clone()).given.extend(given);
        if self.flow.has_items {
            self.give_items(node, expr);
        }
    }

    /// Record what the items of the place `node` are given where it is given `expr`,
    /// when that is a new container.
    pub(super) fn give_items(&mut self, node: &Node, expr: &Expr) {
        let item = |step: u8| item_of(node, step);
        match expr {
            Expr::If(either) => {
                self.give_items(node, &either.body);
                self.give_items(node, &either.orelse);
                return;
            }
            Expr::BoolOp(either) => {
                for value in &either.values {
                    self.give_items(node, value);
                }
                return;
            }
            Expr::Named(named) => return self.give_items(node, &named.value),
            Expr::List(_)
            | Expr::Set(_)
            | Expr::ListComp(_)
            | Expr::SetComp(_)
            | Expr::Generator(_) => self.give_each(&item(0), expr),
            Expr::Tuple(tuple) => {
                for (step, value) in (0_u8..).zip(&tuple.elts) {
                    self.give_to(&item(step), value);
                }
            }
            Expr::Dict(dict) => {
                for entry in &dict.items {
                    if let Some(key) = &entry.key {
                        self.give_to(&item(0), key);
                        self.give_to(&item(1), &entry.value);
                    } else {
                        self.give_entries(node, &entry.value);
                    }
                }
            }
            Expr::DictComp(made) => {
                self.give_to(&item(1), &made.value);
                if let Some(key) = &made.key {
                    self.give_to(&item(0), key);
                }
            }
            Expr::Call(call) if self.give_made(node, call) => {}
            _ => return,
        }
        let written = self.reader.here(expr);
        self.flow.node(node.clone()).made.insert(written);
    }

    /// Record what the items of the place `node` are given by `call`, and whether that
    /// makes a new container.
    fn give_made(&mut self, node: &Node, call: &ExprCall) -> bool {
        let Expr::Name(class) = called_name(&call.func) else {
            return false;
        };
        match (class.id.as_str(), call.arguments.args.as_ref()) {
            // `field(default_factory=list)` of a dataclass.
            ("field", _) => {
                let factory = call.arguments.find_keyword("default_factory");
                match factory.map(|keyword| &keyword.value) {
                    Some(Expr::Name(made)) => {
                        return matches!(made.id.as_str(), "list" | "dict" | "set" | "deque");
                    }
                    Some(Expr::Lambda(made)) => self.give_items(node, &made.body),
                    _ => return false,
                }
            }
            ("list" | "set" | "frozenset" | "deque", []) => {}
            ("list" | "set" | "frozenset" | "deque" | "sorted", [of, ..]) => {
                self.give_each(&item_of(node, 0), of);
            }
            ("dict" | "OrderedDict", given) => self.give_all_entries(node, given, call),
            ("defaultdict", [factory, given @ ..]) => {
                let source = match factory {
                    Expr::Name(name) if matches!(name.id.as_str(), "list" | "set" | "dict") => {
                        Source::Type(name.id.to_string())
                    }
                    _ => Source::Unknown,
                };
                let written = self.reader.here(factory);
                self.flow
                    .node(item_of(node, 1))
                    .given
                    .insert((written, source));
                self.give_all_entries(node, given, call);
            }
            _ => return false,
        }
        true
    }

    /// Record that the place `node` is given each item of `iterable`.
    pub(super) fn give_each(&mut self, node: &Node, iterable: &Expr) {
        if let Expr::List(ruff_python_ast::ExprList { elts, .. })
        | Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. })
        | Expr::Set(ruff_python_ast::ExprSet { elts, .. }) = iterable
        {
            for value in elts {
                match value {
                    Expr::Starred(rest) => self.give_each(node, &rest.value),
                    one => self.give_to(node, one),
                }
            }
            return;
        }
        if let Expr::ListComp(ruff_python_ast::ExprListComp { elt, .. })
        | Expr::SetComp(ruff_python_ast::ExprSetComp { elt, .. })
        | Expr::Generator(ruff_python_ast::ExprGenerator { elt, .. }) = iterable
        {
            return self.give_to(node, elt);
        }
        let stepped = self.reader.stepped(self.flow, iterable);
        let source = match stepped.as_slice() {
            [Some(items)] => Source::Place(items.clone(), String::new()),
            _ => Source::Unknown,
        };
        let written = self.reader.here(iterable);
        self.flow.node(node.clone()).given.insert((written, source));
    }

    /// Record that the dictionary at `node` is given the entries of each of `mappings`,
    /// and one for each argument that `call` passes by name.
    fn give_all_entries(&mut self, node: &Node, mappings: &[Expr], call: &ExprCall) {
        for mapping in mappings {
            self.give_entries(node, mapping);
        }
        for named in &call.arguments.keywords {
            let Some(name) = &named.arg else {
                self.give_entries(node, &named.value);
                continue;
            };
            let key = (self.reader.here(name), Source::Type("str".to_owned()));
            self.flow.node(item_of(node, 0)).given.insert(key);
            self.give_to(&item_of(node, 1), &named.value);
        }
    }

    /// Record that the dictionary at `node` is given the entries of `mapping`.
    pub(super) fn give_entries(&mut self, node: &Node, mapping: &Expr) {
        if matches!(mapping, Expr::Dict(_) | Expr::DictComp(_)) {
            return self.give_items(node, mapping);
        }
        // `dict([("a", 1)])`.
        if let Expr::List(pairs) = mapping
            && let Some(entries) = pairs.elts.iter().map(pair_of).collect::<Option<Vec<_>>>()
        {
            for [key, value] in entries {
                self.give_to(&item_of(node, 0), key);
                self.give_to(&item_of(node, 1), value);
            }
            return;
        }
        let written = self.reader.here(mapping);
        for step in [0, 1] {
            let source = self
                .reader
                .items_of(self.flow, mapping, step)
                .map_or(Source::Unknown, |from| Source::Place(from, String::new()));
            let items = self.flow.node(item_of(node, step));
            items.given.insert((written, source));
        }
    }

    /// Record that `target`, whose place is `node`, takes the items of `given` as well.
    pub(super) fn put_all(&mut self, target: &Expr, node: &Node, given: &Expr) {
        match self.reader.container(target).as_deref().map(value_step) {
            Some(0) => {
                self.give_each(&item_of(node, 0), given);
            }
            Some(_) => self.give_entries(node, given),
            None => {}
        }
    }

    /// Record what `call`, of a method of a container, puts in it.
    pub(super) fn put_in(&mut self, call: &ExprCall) {
        let Expr::Attribute(method) = call.func.as_ref() else {
            return;
        };
        let Some(container) = self.reader.container(&method.value) else {
            return;
        };
        let Some(node) = self.reader.origin(self.flow, &method.value) else {
            return;
        };
        let items = item_of(&node, value_step(&container));
        match (method.attr.as_str(), call.arguments.args.as_ref()) {
            ("append" | "appendleft" | "add", [value]) | ("insert" | "setdefault", [_, value]) => {
                self.give_to(&items, value);
            }
            ("update", given) if value_step(&container) == 1 => {
                self.give_all_entries(&node, given, call);
            }
            ("extend" | "extendleft" | "update", given) => {
                for each in given {
                    self.put_all(&method.value, &node, each);
                }
            }
            _ => {}
        }
    }

    /// Record that `target` is given what the place `item` holds, or a value of no
    /// known type.
    pub(super) fn store_item(&mut self, target: &Expr, items: &[Option<Node>]) {
        match (target, items) {
            (Expr::Tuple(tuple), [_, _, ..]) if tuple.elts.len() == items.len() => {
                for (part, item) in tuple.elts.iter().zip(items) {
                    self.store_item(part, std::slice::from_ref(item));
                }
            }
            (Expr::Tuple(tuple), [Some((at, steps))]) => {
                for (step, part) in (0_u8..).zip(&tuple.elts) {
                    let mut inner = steps.clone();
                    inner.push(step);
                    self.store_item(part, &[Some((*at, inner))]);
                }
            }
            (Expr::Name(_), [Some(item)]) => {
                if let Some(at) = self.reader.named_place(self.flow, target) {
                    let source = (
                        self.reader.here(target),
                        Source::Place(item.clone(), String::new()),
                    );
                    self.flow.place(at).given.insert(source);
                }
            }
            _ => self.store(target, None),
        }
    }

    /// Record that the place at `position` is given a value of no known type.
    pub(super) fn give_unknown(&mut self, position: Position) {
        self.flow
            .place(position)
            .given
            .insert((position, Source::Unknown));
    }

    /// Record `annotation` for the place at `position`.
    pub(super) fn annotate(&mut self, position: Position, annotation: &Expr) {
        self.flow.place(position).is_annotated = true;
        self.annotate_node((position, Vec::new()), annotation);
    }

    /// Record `annotation` for the place `node`, and what it says of its items.
    pub(super) fn annotate_node(&mut self, node: Node, annotation: &Expr) {
        let (collections, others): (Vec<_>, Vec<_>) = annotation_arms(annotation)
            .into_iter()
            .partition(|arm| is_abstract_annotation(arm));
        let written = |arm: &Expr| self.text.get(arm.range().to_std_range());
        // Which of two collections a value goes to, no type here says.
        let [collection] = collections.as_slice() else {
            let mut holders = others.into_iter().filter_map(|arm| match arm {
                Expr::Subscript(subscript) => {
                    container_arguments(written(arm)?).map(|_| subscript.slice.as_ref())
                }
                _ => None,
            });
            if let (true, Some(arguments), None) =
                (collections.is_empty(), holders.next(), holders.next())
            {
                let every = match arguments {
                    Expr::Tuple(parts) => parts.elts.as_slice(),
                    one => std::slice::from_ref(one),
                };
                for (step, argument) in (0_u8..).zip(every) {
                    self.annotate_node(item_of(&node, step), argument);
                }
            }
            return;
        };
        let beside = others
            .iter()
            .filter_map(|arm| written(arm).map(str::to_owned))
            .collect();
        let slot = written(collection)
            .and_then(Collection::of)
            .map(|read| Slot {
                annotation: self.reader.here(*collection),
                collection: read,
                beside,
            });
        self.flow.has_items |= !node.1.is_empty() && slot.is_some();
        self.flow.node(node).slot = slot;
    }

    /// Record that `target` is given `value`, or a value nothing says the type of.
    pub(super) fn store(&mut self, target: &Expr, value: Option<&Expr>) {
        match target {
            Expr::Tuple(ruff_python_ast::ExprTuple { elts, .. })
            | Expr::List(ruff_python_ast::ExprList { elts, .. }) => {
                let written = value.and_then(|given| parts_beside(elts, given));
                for (at, part) in elts.iter().enumerate() {
                    self.store(part, written.and_then(|parts| parts.get(at)));
                }
            }
            Expr::Starred(starred) => self.store(&starred.value, None),
            Expr::Name(_) | Expr::Attribute(_) => {
                let Some(position) = self.reader.named_place(self.flow, target) else {
                    if let Expr::Attribute(attribute) = target {
                        self.flow.untyped_names.insert(attribute.attr.to_string());
                    }
                    return;
                };
                match value {
                    Some(given) => self.give(position, given),
                    None => self.give_unknown(position),
                }
            }
            // A slice takes the items of what it is given.
            Expr::Subscript(place) if self.flow.has_items && place.slice.is_slice_expr() => {
                if let (Some(node), Some(given)) = (self.reader.origin(self.flow, target), value) {
                    self.put_all(&place.value, &node, given);
                }
            }
            Expr::Subscript(_) if self.flow.has_items => {
                match (self.reader.origin(self.flow, target), value) {
                    (Some(node), Some(given)) => self.give_to(&node, given),
                    (Some(node), None) => {
                        let unknown = (self.reader.here(target), Source::Unknown);
                        self.flow.node(node).given.insert(unknown);
                    }
                    (None, _) => {}
                }
            }
            _ => {}
        }
    }

    /// Record the names of type parameters.
    pub(super) fn declare_type_params(&mut self, written: Option<&TypeParams>) {
        self.flow.type_params.extend(
            written
                .into_iter()
                .flatten()
                .map(|param| param.name().to_string()),
        );
    }

    /// Record the parameters and the result of `function`.
    pub(super) fn declare_function(&mut self, function: &StmtFunctionDef) {
        let result = self.reader.here(&function.name);
        let mut parameters = Vec::new();
        for parameter in &function.parameters {
            let written = parameter.as_parameter();
            let at = self.reader.here(&written.name);
            parameters.push((written.name.to_string(), at));
            if let Some(annotation) = &written.annotation {
                self.annotate(at, annotation);
            }
            self.flow.place(at).is_copied =
                self.class.is_none() || function.name.as_str() != "__init__";
        }
        if let Some(annotation) = &function.returns {
            self.annotate(result, annotation);
        }
        self.flow
            .functions
            .insert(result, parameters.iter().map(|(_, at)| *at).collect());
        if let Some(class) = self.class {
            let method = Method { result, parameters };
            self.flow
                .classes
                .entry(class)
                .or_default()
                .methods
                .insert(function.name.to_string(), method);
        }
    }

    /// Record what the body of `function` returns, and the defaults of its parameters.
    pub(super) fn record_function(&mut self, function: &StmtFunctionDef) {
        let result = self.reader.here(&function.name);
        // What a decorator makes of a function, its callers call.
        let is_plain = function.decorator_list.iter().all(|decorator| {
            let name = match &decorator.expression {
                Expr::Name(name) => name.id.as_str(),
                Expr::Attribute(attribute) => attribute.attr.as_str(),
                _ => "",
            };
            matches!(
                name,
                "property"
                    | "staticmethod"
                    | "classmethod"
                    | "abstractmethod"
                    | "override"
                    | "final"
            )
        });
        for parameter in &function.parameters {
            let at = self.reader.here(&parameter.as_parameter().name);
            if let Some(default) = parameter.default() {
                self.give(at, default);
            }
            if parameter.is_variadic() || !is_plain {
                self.give_unknown(at);
            }
        }
        let mut body = OwnBody::default();
        body.visit_body(&function.body);
        if function.is_async || !is_plain {
            self.give_unknown(result);
        } else if body.yields {
            self.yield_from(result, function.returns.as_deref());
        }
        for returned in body.returned {
            self.give(result, returned);
        }
    }

    /// Record that the function at `result` is a generator, which makes an iterator
    /// whatever its annotation says.
    pub(super) fn yield_from(&mut self, result: Position, annotation: Option<&Expr>) {
        self.flow.place(result).slot = None;
        let item = match annotation {
            Some(Expr::Subscript(subscript)) => match subscript.slice.as_ref() {
                Expr::Tuple(parts) => parts.elts.first(),
                one => Some(one),
            },
            _ => None,
        };
        let made = item.and_then(|written| self.text.get(written.range().to_std_range()));
        let source = made.map_or(Source::Unknown, |written| {
            Source::Type(format!("Iterator[{written}]"))
        });
        self.flow.place(result).given.insert((result, source));
    }

    /// Record the class `written`.
    pub(super) fn declare_class(&mut self, written: &StmtClassDef) -> Position {
        let at = self.reader.here(&written.name);
        let bases = written
            .arguments
            .iter()
            .flat_map(|arguments| &arguments.args);
        let mut class = Class::default();
        for base in bases {
            let named = match base {
                Expr::Subscript(subscript) => subscript.value.as_ref(),
                bare => bare,
            };
            class.is_protocol |= matches!(named, Expr::Name(name) if name.id.as_str() == "Protocol")
                || matches!(named, Expr::Attribute(name) if name.attr.as_str() == "Protocol");
            // A display makes a `TypedDict`, whose items it does not name.
            if matches!(named, Expr::Name(name) if name.id.as_str() == "TypedDict")
                || matches!(named, Expr::Attribute(name) if name.attr.as_str() == "TypedDict")
            {
                self.flow.escaped.insert(at);
            }
            class
                .bases
                .extend(self.reader.named_place(self.flow, named));
        }
        self.flow.classes.insert(at, class);
        at
    }

    /// Record what `call` gives the parameters of what it calls.
    pub(super) fn record_call(&mut self, call: &ExprCall) {
        let called = call_signature_details(self.reader.model, call);
        let named = match call.func.as_ref() {
            Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
            Expr::Name(name) => Some(name.id.as_str()),
            _ => None,
        };
        if called.is_empty() {
            self.flow.untyped_names.extend(named.map(str::to_owned));
        }
        if named == Some("setattr") {
            match call.arguments.args.get(1) {
                Some(Expr::StringLiteral(name)) => {
                    self.flow
                        .untyped_names
                        .insert(name.value.to_str().to_owned());
                }
                _ => self.flow.stores_any_name = true,
            }
        }
        for signature in called {
            for (argument, taken) in call
                .arguments
                .iter_source_order()
                .zip(&signature.argument_to_displayed_parameter_mapping)
            {
                let definition = taken
                    .and_then(|index| signature.parameters.get(index))
                    .and_then(|parameter| parameter.definition);
                let place = definition.and_then(|found| {
                    self.reader
                        .place_of(self.flow, &[ResolvedDefinition::Definition(found)])
                });
                match (place, argument) {
                    (Some(at), ArgOrKeyword::Arg(value)) if !value.is_starred_expr() => {
                        self.give(at, value);
                    }
                    (Some(at), ArgOrKeyword::Keyword(keyword)) if keyword.arg.is_some() => {
                        self.give(at, &keyword.value);
                    }
                    (Some(at), _) => self.give_unknown(at),
                    // `replace(holder, items=xs)` stores an attribute of that name.
                    (None, ArgOrKeyword::Keyword(keyword)) => self
                        .flow
                        .untyped_names
                        .extend(keyword.arg.as_ref().map(ToString::to_string)),
                    // A class whose parameters are not written, as a `NamedTuple`.
                    (None, ArgOrKeyword::Arg(_)) => self
                        .flow
                        .escaped
                        .extend(self.reader.named_place(self.flow, called_name(&call.func))),
                }
            }
        }
    }
}

impl FlowCollector<'_, '_> {
    /// Record what `stmt` declares.
    fn declare(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::AnnAssign(assign) => {
                let at = self.reader.here(assign.target.as_ref());
                self.annotate(at, &assign.annotation);
                if let (Some(class), Expr::Name(name)) = (self.class, assign.target.as_ref()) {
                    self.flow
                        .classes
                        .entry(class)
                        .or_default()
                        .attributes
                        .insert(name.id.to_string(), at);
                }
            }
            Stmt::Assign(assign) => {
                if let (Expr::Call(call), [Expr::Name(name)]) =
                    (assign.value.as_ref(), assign.targets.as_slice())
                    && matches!(called_name(&call.func), Expr::Name(made) if made.id.as_str() == "TypeVar")
                {
                    self.flow.type_params.insert(name.id.to_string());
                }
            }
            _ => {}
        }
    }

    /// Record what the variables of `stmt` are given.
    fn record(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Assign(assign) => assign
                .targets
                .iter()
                .for_each(|target| self.store(target, Some(&assign.value))),
            Stmt::AnnAssign(assign) => {
                if let Some(value) = &assign.value {
                    self.store(&assign.target, Some(value));
                }
            }
            Stmt::For(each) if self.flow.has_items => {
                let items = self.reader.stepped(self.flow, &each.iter);
                self.store_item(&each.target, &items);
            }
            Stmt::For(each) => self.store(&each.target, None),
            Stmt::AugAssign(update) if self.flow.has_items => {
                if let Some(node) = self.reader.origin(self.flow, &update.target) {
                    self.put_all(&update.target, &node, &update.value);
                }
            }
            Stmt::With(with) => with
                .items
                .iter()
                .filter_map(|item| item.optional_vars.as_deref())
                .for_each(|target| self.store(target, None)),
            _ => {}
        }
    }
}

impl<'ast> Visitor<'ast> for FlowCollector<'_, '_> {
    fn visit_annotation(&mut self, _annotation: &'ast Expr) {}

    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        let is_declared = self.step == Step::Declarations;
        match stmt {
            Stmt::FunctionDef(function) => {
                if is_declared {
                    self.declare_type_params(function.type_params.as_deref());
                    self.declare_function(function);
                } else {
                    self.record_function(function);
                }
                let class = self.class.take();
                walk_stmt(self, stmt);
                self.class = class;
                return;
            }
            Stmt::ClassDef(written) => {
                self.declare_type_params(written.type_params.as_deref());
                let at = if is_declared {
                    self.declare_class(written)
                } else {
                    self.reader.here(&written.name)
                };
                let class = self.class.replace(at);
                self.visit_body(&written.body);
                self.class = class;
                return;
            }
            _ if is_declared => self.declare(stmt),
            _ => self.record(stmt),
        }
        walk_stmt(self, stmt);
    }

    // The class that a pattern or an `except` asks about is no value.
    fn visit_pattern(&mut self, pattern: &'ast Pattern) {
        if let Pattern::MatchClass(asked) = pattern {
            asked
                .arguments
                .patterns
                .iter()
                .chain(
                    asked
                        .arguments
                        .keywords
                        .iter()
                        .map(|keyword| &keyword.pattern),
                )
                .for_each(|part| self.visit_pattern(part));
        } else {
            walk_pattern(self, pattern);
        }
    }

    fn visit_except_handler(&mut self, handler: &'ast ExceptHandler) {
        let ExceptHandler::ExceptHandler(taken) = handler;
        self.visit_body(&taken.body);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        if self.step == Step::Declarations {
            return;
        }
        match expr {
            Expr::Named(named) => self.store(&named.target, Some(&named.value)),
            Expr::Call(call) => {
                self.record_call(call);
                if self.flow.has_items {
                    self.put_in(call);
                }
                // What is called, and what a value is asked to be, is no value.
                match called_name(&call.func) {
                    Expr::Name(_) => {}
                    Expr::Attribute(attribute) => self.visit_receiver(&attribute.value),
                    other => self.visit_expr(other),
                }
                let is_test = matches!(call.func.as_ref(), Expr::Name(name) if matches!(name.id.as_str(), "isinstance" | "issubclass"));
                for argument in
                    call.arguments
                        .args
                        .iter()
                        .take(if is_test { 1 } else { usize::MAX })
                {
                    self.visit_expr(argument);
                }
                call.arguments
                    .keywords
                    .iter()
                    .for_each(|keyword| self.visit_expr(&keyword.value));
                return;
            }
            Expr::Attribute(attribute) => {
                if attribute.ctx == ExprContext::Load
                    && let Some(at) = self.reader.named_place(self.flow, expr)
                {
                    self.flow.escaped.insert(at);
                }
                self.visit_receiver(&attribute.value);
                return;
            }
            Expr::Name(name) if name.ctx == ExprContext::Load => {
                if let Some(at) = self.reader.named_place(self.flow, expr) {
                    self.flow.escaped.insert(at);
                }
            }
            Expr::ListComp(ruff_python_ast::ExprListComp { generators, .. })
            | Expr::SetComp(ruff_python_ast::ExprSetComp { generators, .. })
            | Expr::Generator(ruff_python_ast::ExprGenerator { generators, .. }) => {
                self.store_clauses(generators);
            }
            Expr::DictComp(made) => self.store_clauses(&made.generators),
            _ => {}
        }
        walk_expr(self, expr);
    }
}

impl FlowCollector<'_, '_> {
    /// Record what each target of the `clauses` of a comprehension is given.
    pub(super) fn store_clauses(&mut self, clauses: &[ruff_python_ast::Comprehension]) {
        if !self.flow.has_items {
            return;
        }
        for clause in clauses {
            let items = self.reader.stepped(self.flow, &clause.iter);
            self.store_item(&clause.target, &items);
        }
    }

    /// Read `receiver`, whose attribute is read or called: a class there is no value.
    fn visit_receiver(&mut self, receiver: &Expr) {
        if !receiver.is_name_expr() {
            self.visit_expr(receiver);
        }
    }
}
