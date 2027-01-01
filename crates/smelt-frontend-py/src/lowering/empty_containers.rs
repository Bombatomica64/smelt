// The element type of a container made empty and filled later.
//
// `names = []` says nothing of what the list holds; `names.append(line)` after it
// does. A person who reads the two writes `Vec<String>`, and so does this: the
// statements of the scope are read for what they put in each name, and the type of
// an unannotated empty container is made of the types `ty` gave those values. A
// value `ty` has no type for makes it a container of any values.
//
// A display that holds something already, `found = {"name": name}`, holds what is put
// in it later too: with `found["count"] = 3` it is a `Dict` of either.
//
// What is put in a container inside another counts for the inner one:
// `groups[key].append(line)` says that the values of `groups` are lists of `line`.

/// One thing that a scope puts in a container.
#[derive(Debug, Clone)]
enum Put {
    /// An item: `names.append(line)`.
    Item(Expr),
    /// Every item of an iterable: `names.extend(lines)`.
    Items(Expr),
    /// A value under a key: `sizes[name] = size`.
    Entry(Expr, Expr),
    /// A value combined with the one under a key: `sizes[name] += size`.
    Combined(Expr, Expr),
    /// Nothing: the container itself goes to this place, `self.rows[name] = names`.
    Into(Expr),
    /// The container itself becomes an item of this one: `rows.append(names)`.
    Among(Expr),
    /// Another value for the name itself: `names = None`.
    Whole(Expr),
    /// A value for the name itself that no expression writes: the target `name` of
    /// `for name, size in rows`, of `name, size = row` or of a `with`.
    Part(Expr),
    /// Something in the container: under a key (`groups[key].append(line)`), or under any
    /// of them (`for group in groups.values(): group.append(line)`).
    Inside(Option<Expr>, Box<Self>),
}

impl Put {
    /// Whether the name itself gets another value, not the container it has.
    const fn is_for_name(&self) -> bool {
        matches!(self, Self::Whole(_) | Self::Part(_))
    }
}

/// The puts of a scope, by the name of the container.
type Puts = HashMap<String, Vec<Put>>;

/// The types of what one [`Put`] stores.
struct StoredTypes {
    /// The key, in a dictionary.
    key: Option<TypeId>,
    /// The value or item.
    item: Option<TypeId>,
    /// Whether it stores a value whose type is not known.
    is_unknown: bool,
}

/// The kind of a container that is made empty.
#[derive(Debug, Clone)]
enum EmptyContainer {
    /// `[]` or `list()`.
    List,
    /// `set()`.
    Set,
    /// `{}` or `dict()`.
    Dict,
    /// One of `collections`, with the factory of a `defaultdict`.
    Collection(PyCollectionClass, Option<Expr>),
}

/// Collects the [`Puts`] of a scope and of the functions in it that see its names.
#[derive(Default)]
struct PutCollector {
    /// What was found.
    found: Puts,
    /// The names that each function around the statement binds itself.
    own: Vec<HashSet<String>>,
    /// Each place whose container another name is given, with that name, and whether the
    /// name is given each thing in the container instead.
    others: Vec<(Expr, String, bool)>,
}

/// Takes the puts that [`put_by_statement`] and [`put_by_expression`] find.
trait PutSink {
    /// Record `put` of the container that `place`, a name or an attribute, reads.
    fn put(&mut self, place: &Expr, put: Put);
}

/// Record in `sink` that `place` is given `put`: the container itself or, for a place in
/// it, something under a key.
fn put_in(sink: &mut impl PutSink, place: &Expr, put: Put) {
    match place {
        Expr::Subscript(sub) if !sub.slice.is_slice_expr() => put_in(sink, &sub.value, Put::Inside(Some(sub.slice.as_ref().clone()), Box::new(put))),
        // `groups.setdefault(key, []).append(line)`
        Expr::Call(call) => {
            if let (Expr::Attribute(method), [key, ..]) = (call.func.as_ref(), call.arguments.args.as_ref())
                && method.attr.as_str() == "setdefault"
            {
                put_in(sink, &method.value, Put::Inside(Some(key.clone()), Box::new(put)));
            }
        }
        _ => sink.put(place, put),
    }
}

/// The place whose items or values the loop `each` goes over, with the name it gives them.
fn looped_containers(each: &StmtFor) -> Option<(&Expr, &str)> {
    let over = each.iter.as_ref();
    let view = over.as_call_expr().filter(|call| call.arguments.is_empty()).and_then(|call| call.func.as_attribute_expr());
    let (place, target) = match (view, each.target.as_ref()) {
        (Some(method), target) if method.attr.as_str() == "values" => (method.value.as_ref(), target),
        (Some(method), Expr::Tuple(pair)) if method.attr.as_str() == "items" => (method.value.as_ref(), pair.elts.get(1)?),
        (None, target) => (over, target),
        _ => return None,
    };
    Some((place, expr_simple_name(target)?))
}

/// Record in `sink` that each name in `target` is given a part of a value.
fn put_parts(sink: &mut impl PutSink, target: &Expr) {
    match target {
        Expr::Name(_) => put_in(sink, target, Put::Part(target.clone())),
        Expr::Tuple(tuple) => tuple.elts.iter().for_each(|each| put_parts(sink, each)),
        Expr::List(list) => list.elts.iter().for_each(|each| put_parts(sink, each)),
        Expr::Starred(rest) => put_parts(sink, &rest.value),
        _ => {}
    }
}

/// Record in `sink` what `value` puts in a container when `target` is given it.
fn put_by_target(sink: &mut impl PutSink, target: &Expr, value: &Expr) {
    match (target, value) {
        (Expr::Name(_), _) => put_in(sink, target, Put::Whole(value.clone())),
        // `row["a"], row["b"] = 1, 2`
        (Expr::Tuple(targets), Expr::Tuple(values)) if targets.len() == values.len() && !targets.iter().chain(values).any(Expr::is_starred_expr) => {
            for (each, given) in targets.iter().zip(values) {
                put_by_target(sink, each, given);
            }
        }
        (Expr::Tuple(_) | Expr::List(_), _) => put_parts(sink, target),
        _ => {
            if value.is_name_expr() {
                put_in(sink, value, Put::Into(target.clone()));
            }
            if let Expr::Subscript(sub) = target {
                put_in(sink, &sub.value, if sub.slice.is_slice_expr() { Put::Items(value.clone()) } else { Put::Entry(sub.slice.as_ref().clone(), value.clone()) });
            }
        }
    }
}

/// Record in `sink` what the assignment `stmt` puts in a container.
fn put_by_statement(sink: &mut impl PutSink, stmt: &Stmt) {
    match stmt {
        Stmt::Assign(assign) => {
            for target in &assign.targets {
                put_by_target(sink, target, &assign.value);
            }
        }
        Stmt::AugAssign(aug) => match aug.target.as_ref() {
            Expr::Subscript(sub) if !sub.slice.is_slice_expr() => {
                put_in(sink, &sub.value, Put::Combined(sub.slice.as_ref().clone(), aug.value.as_ref().clone()));
            }
            place if matches!(aug.op, Operator::Add | Operator::BitOr) => put_in(sink, place, Put::Items(aug.value.as_ref().clone())),
            _ => {}
        },
        Stmt::For(each) => put_parts(sink, &each.target),
        Stmt::With(with) => with.items.iter().filter_map(|item| item.optional_vars.as_deref()).for_each(|target| put_parts(sink, target)),
        _ => {}
    }
}

/// Record in `sink` what the method call `expr` puts in a container.
fn put_by_expression(sink: &mut impl PutSink, expr: &Expr) {
    if let Expr::Named(named) = expr {
        put_parts(sink, &named.target);
    }
    let Expr::Call(call) = expr else { return };
    let Expr::Attribute(method) = call.func.as_ref() else { return };
    if method.attr.as_str() == "update" {
        // `row.update(name=value)`
        for keyword in &call.arguments.keywords {
            if let Some(key) = keyword.arg.as_ref().and_then(|name| synthesized_expression(&format!("'{name}'"), name.range)) {
                put_in(sink, &method.value, Put::Entry(key, keyword.value.clone()));
            }
        }
    }
    let put = match (method.attr.as_str(), call.arguments.args.as_ref()) {
        ("append" | "appendleft" | "add", [item]) | ("insert", [_, item]) => Put::Item(item.clone()),
        ("extend" | "extendleft" | "update", [items]) => Put::Items(items.clone()),
        ("setdefault", [key, value]) => Put::Entry(key.clone(), value.clone()),
        _ => return,
    };
    if let Put::Item(item) | Put::Entry(_, item) = &put
        && item.is_name_expr()
    {
        put_in(sink, item, Put::Among(method.value.as_ref().clone()));
    }
    put_in(sink, &method.value, put);
}

impl PutSink for PutCollector {
    fn put(&mut self, place: &Expr, put: Put) {
        // Its own items say nothing new of it: `words.extend(words)`.
        let is_itself = matches!(&put, Put::Items(all) if place.is_name_expr() && expr_simple_name(all) == expr_simple_name(place));
        if let Expr::Name(name) = place
            && !is_itself
            && !self.own.iter().any(|names| names.contains(name.id.as_str()))
        {
            self.found.entry(name.id.to_string()).or_default().push(put);
        }
    }
}

impl<'ast> ruff_python_ast::visitor::Visitor<'ast> for PutCollector {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        if let Stmt::FunctionDef(function) = stmt {
            let (stored, declared) = ModuleBuilder::own_name_stores(&function.body);
            let bound = stored.into_keys().filter(|name| !declared.contains(name));
            let params = function.parameters.iter().map(|param| param.name().as_str());
            self.own.push(bound.chain(params).map(str::to_owned).collect());
            ruff_python_ast::visitor::walk_stmt(self, stmt);
            self.own.pop();
            return;
        }
        if let Stmt::Assign(assign) = stmt
            && let ([Expr::Name(other)], place @ (Expr::Name(_) | Expr::Subscript(_)), true) = (assign.targets.as_slice(), assign.value.as_ref(), self.own.is_empty())
        {
            self.others.push((place.clone(), other.id.to_string(), false));
        }
        if let Stmt::For(each) = stmt
            && self.own.is_empty()
            && let Some((place, other)) = looped_containers(each)
        {
            self.others.push((place.clone(), other.to_owned(), true));
        }
        put_by_statement(self, stmt);
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        put_by_expression(self, expr);
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

/// What `stmts` put in each name.
fn puts_of(stmts: &[Stmt]) -> Puts {
    let mut collector = PutCollector::default();
    for stmt in stmts {
        ruff_python_ast::visitor::Visitor::visit_stmt(&mut collector, stmt);
    }
    // What is put in a container through another name of it, one that is only ever
    // this container's.
    let (counts, _) = ModuleBuilder::own_name_stores(stmts);
    for (place, other, is_each) in std::mem::take(&mut collector.others).into_iter().rev() {
        if counts.get(other.as_str()) == Some(&1)
            && let Some(puts) = collector.found.get(&other).cloned()
        {
            for put in puts.into_iter().filter(|put| !put.is_for_name()) {
                put_in(&mut collector, &place, if is_each { Put::Inside(None, Box::new(put)) } else { put });
            }
        }
    }
    collector.found
}

impl ModuleBuilder<'_> {
    /// The type of `value`, a container that is made empty and given to a name
    /// without an annotation, from what `puts` say of the name. `None` for any
    /// other value, and for one that nothing says anything of.
    fn empty_container_type(&mut self, value: &Expr, puts: Option<&Vec<Put>>) -> Option<TypeId> {
        let kind = self.empty_container(value)?;
        let all = puts?.iter().collect::<Vec<_>>();
        self.filled_type(&kind, &all, self.span(value.range()))
    }

    /// The type of `value`, a container that is made empty and given to a name, where
    /// `puts` give it to a place of a type that says what it holds: both are names of
    /// one container.
    fn placed_container_type(&mut self, value: &Expr, puts: Option<&Vec<Put>>, body: &Body) -> Option<TypeId> {
        let kind = self.empty_container(value)?;
        puts?.iter().find_map(|put| {
            let place = match put {
                Put::Into(Expr::Subscript(place)) => self.held_item_type(&place.value, body),
                Put::Into(place) => self.static_receiver_type(place, body),
                Put::Among(container) => self.held_item_type(container, body),
                _ => None,
            }?;
            self.is_of_kind(&kind, place).then_some(place)
        })
    }

    /// Whether `ty` is the type of a container of kind `kind`.
    fn is_of_kind(&mut self, kind: &EmptyContainer, ty: TypeId) -> bool {
        match (kind, self.ctx.krate.types.get(ty)) {
            (EmptyContainer::List, Some(Type::List(_))) | (EmptyContainer::Set, Some(Type::Set(_))) | (EmptyContainer::Dict, Some(Type::Dict(..))) => true,
            (EmptyContainer::Collection(class, _), _) => self.py_collection_of(ty).is_some_and(|held| held.class == *class),
            _ => false,
        }
    }

    /// The type of what `container` holds under each key or position.
    fn held_item_type(&mut self, container: &Expr, body: &Body) -> Option<TypeId> {
        let ty = self.static_receiver_type(container, body)?;
        match self.ctx.krate.types.get(ty) {
            Some(&(Type::List(item) | Type::Set(item) | Type::Dict(_, item))) => Some(item),
            _ => self.py_collection_of(ty).map(|held| held.value),
        }
    }

    /// The type of `value`, a display that is given to a name without an annotation and
    /// that `later` adds values of other types to. `None` where its own items say all.
    fn refilled_display_type(&mut self, value: &Expr, later: Option<&[Put]>) -> Option<TypeId> {
        self.refilled_type(value, later?, &[])
    }

    /// [`Self::refilled_display_type`], where `elsewhere` are the puts of other modules,
    /// each with the types of what it writes.
    fn refilled_type(&mut self, value: &Expr, puts: &[Put], elsewhere: &[(crate::ty_resolve::ResolvedTypes, Vec<Put>)]) -> Option<TypeId> {
        let span = self.span(value.range());
        let holds_empty = self.held_values(value).into_iter().any(|held| self.is_or_holds_empty(held));
        let given = if holds_empty {
            self.holding_type(value, puts, span)
        } else {
            self.literal_value_type(value).or_else(|| self.repeated_type(value, puts, span))
        }?;
        let (mut keys, mut items) = match self.ctx.krate.types.get(given) {
            Some(&(Type::List(item) | Type::Set(item))) => (Vec::new(), vec![item]),
            Some(&Type::Dict(key, item)) => (vec![key], vec![item]),
            _ => return None,
        };
        let is_dict = !keys.is_empty();
        let mut stored = self.stored_types(puts, is_dict, span);
        for (types, others) in elsewhere {
            let own = std::mem::replace(&mut self.resolved_types, types.clone());
            stored.extend(self.stored_types(others, is_dict, span));
            self.resolved_types = own;
        }
        // A value of no known type is checked where it goes into a known one;
        // `None` alone is none.
        let none = self.intern_type(Type::UNDEFINED);
        if items == [none] && stored.iter().any(|put| put.is_unknown) {
            items.push(self.put_unknown(span));
        }
        for put in stored {
            self.add_put(&mut items, put.item);
            if is_dict {
                self.add_put(&mut keys, put.key);
            }
        }
        if !holds_empty && items.len() == 1 && keys.len() <= 1 {
            return None;
        }
        let item = self.put_union(items, span)?;
        let ty = match self.ctx.krate.types.get(given) {
            Some(Type::List(_)) => Type::List(item),
            Some(Type::Set(_)) => Type::Set(item),
            _ => Type::Dict(self.put_union(keys, span)?, item),
        };
        Some(self.intern_type(ty))
    }

    /// The items or values that the display, comprehension or `fromkeys` `value` says its
    /// container is made with.
    fn held_values<'expr>(&self, value: &'expr Expr) -> Vec<&'expr Expr> {
        match value {
            Expr::List(list) => list.elts.iter().collect(),
            Expr::Dict(dict) => dict.items.iter().map(|item| &item.value).collect(),
            Expr::ListComp(list) => vec![list.elt.as_ref()],
            Expr::DictComp(dict) => vec![dict.value.as_ref()],
            Expr::Call(call) => self.keyed_alike(call).and_then(|made| made.value).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// Whether `value` makes an empty container, or one with such a container in it.
    fn is_or_holds_empty(&self, value: &Expr) -> bool {
        self.empty_container(value).is_some() || self.held_values(value).into_iter().any(|held| self.is_or_holds_empty(held))
    }

    /// The type of `value`, a container made with empty ones in it, from what `puts` put in
    /// those: `{"read": [], "left": []}` is filled by `groups[name].append(3)`. One that is
    /// never filled is of the type of another of its kind, in it or put there later. `None`
    /// where nothing says what one of them holds.
    fn holding_type(&mut self, value: &Expr, puts: &[Put], span: Span) -> Option<TypeId> {
        let given = puts.iter().filter_map(|put| match put {
            Put::Inside(_, inner) => Some(inner.as_ref().clone()),
            // `groups[key] += lines`
            Put::Combined(_, all) => Some(Put::Items(all.clone())),
            _ => None,
        });
        let inside = given.collect::<Vec<_>>();
        let (mut items, mut unfilled) = (Vec::new(), Vec::new());
        for held in self.held_values(value) {
            let item = match self.empty_container(held) {
                Some(empty) => self.filled_type(&empty, &inside.iter().collect::<Vec<_>>(), span).or_else(|| {
                    unfilled.push(empty);
                    None
                }),
                None => Some(self.refilled_type(held, &inside, &[]).or_else(|| self.display_item_type(held))?),
            };
            self.add_put(&mut items, item);
        }
        if !unfilled.is_empty() {
            for put in self.stored_types(puts, !value.is_list_expr() && !value.is_list_comp_expr(), span) {
                self.add_put(&mut items, put.item);
            }
        }
        if unfilled.iter().any(|kind| !items.iter().any(|item| self.is_of_kind(kind, *item))) {
            return None;
        }
        let item = self.put_union(items, span)?;
        let keys = match value {
            Expr::Dict(dict) => dict.items.iter().map(|item| item.key.as_ref().and_then(|written| self.display_item_type(written))).collect::<Option<Vec<_>>>()?,
            Expr::DictComp(dict) => vec![self.put_type(dict.key.as_ref()?, span)],
            Expr::Call(call) => vec![self.put_items(self.keyed_alike(call)?.keys, span)],
            _ => return Some(self.intern_type(Type::List(item))),
        };
        let key = self.put_union(keys, span)?;
        Some(self.intern_type(Type::Dict(key, item)))
    }

    /// Refuse an item of type `given` in a container of `slot`s that only has `None`s, or a
    /// number, `bool` or `str` in one of `None`s and another type: one that no store the
    /// program makes by a name or an attribute gives this type.
    fn require_none(&mut self, given: TypeId, slot: TypeId, span: Span) -> Result<(), SmeltError> {
        let types = &self.ctx.krate.types;
        let fits = match types.get(slot) {
            Some(Type::None(_)) => matches!(types.get(given), Some(Type::None(_) | Type::PyValue)),
            Some(Type::Optional(..)) if matches!(types.get(given), Some(Type::Bool | Type::PyInt | Type::Float | Type::PyStr)) => self.is_value_of(given, slot),
            _ => true,
        };
        if fits {
            return Ok(());
        }
        Err(SmeltError::unsupported(span, "a container of `None`s is given another value where its type is not known to change"))
    }

    /// The types of what each of `puts` stores in a dictionary, or in a list or set.
    fn stored_types(&mut self, puts: &[Put], is_dict: bool, span: Span) -> Vec<StoredTypes> {
        let types = puts.iter().map(|put| {
            let (key, item) = match put {
                Put::Item(item) => (None, self.display_item_type(item)),
                Put::Items(all) if is_dict => {
                    let (key, item) = self.put_entries(all, span);
                    (Some(key), Some(item))
                }
                Put::Items(all) => (None, Some(self.put_items(all, span))),
                Put::Entry(key, item) => (self.display_item_type(key), self.stored_display_type(item, puts, span)),
                // The value under the key keeps its type, and what is in it is its own.
                Put::Combined(..) | Put::Inside(..) | Put::Whole(_) | Put::Part(_) | Put::Into(_) | Put::Among(_) => (None, None),
            };
            StoredTypes { key, item, is_unknown: item.is_none() && matches!(put, Put::Item(_) | Put::Entry(..)) }
        });
        types.collect()
    }

    /// The type of `value`, a comprehension or a `fromkeys`, by what it says itself:
    /// each item of the first, and the keys and the one value of the other.
    fn repeated_type(&mut self, value: &Expr, puts: &[Put], span: Span) -> Option<TypeId> {
        let Some(made) = value.as_call_expr().and_then(|call| self.keyed_alike(call)) else {
            return self.comprehension_type(value, span);
        };
        let key = self.put_items(made.keys, span);
        let item = match made.value {
            Some(given) => self.stored_display_type(given, puts, span)?,
            None => self.intern_type(Type::UNDEFINED),
        };
        Some(self.intern_type(Type::Dict(key, item)))
    }

    /// The type of a variable without an annotation that is first given `value`, of type
    /// `first`, from the values that `puts` give it later: with `size = 1` in one branch
    /// and `size = "all"` in another it holds either. After `best = None`, which says
    /// nothing of what comes later, a value that `ty` has no type for makes it an `Any`.
    fn rebound_type(&mut self, (value, first): (Option<&Expr>, TypeId), puts: Option<&Vec<Put>>, span: Span) -> TypeId {
        let Some(puts) = puts else { return first };
        let written = value.and_then(|value| self.display_item_type(value));
        let is_none = matches!(self.ctx.krate.types.get(first), Some(Type::None(_)));
        let mut held = vec![first];
        for put in puts {
            let later = match put {
                Put::Whole(later) => later,
                Put::Part(later) if is_none => later,
                _ => continue,
            };
            if value.is_some_and(|value| later.range() == value.range()) {
                continue;
            }
            let known = self.display_item_type(later).or_else(|| self.comprehension_type(later, span)).or_else(|| is_none.then(|| self.put_unknown(span)));
            let Some(ty) = known.filter(|ty| written != Some(*ty)) else {
                continue;
            };
            if is_none && self.is_python_value(ty) {
                return ty;
            }
            // Beside a list of any values, one of `str`s is a list of any values too.
            let is_wider = |this: &Self, known: TypeId| !this.is_python_value(ty) && this.holds_python_value(ty) && !this.holds_python_value(known) && this.is_shared_at(known, ty);
            if let Some(narrower) = held.iter_mut().find(|known| is_wider(self, **known)) {
                *narrower = ty;
            } else if !held.iter().any(|known| self.is_stored_as(ty, *known)) {
                held.push(ty);
            }
        }
        match held.as_slice() {
            [only] => *only,
            _ => self.put_union(held, span).unwrap_or(first),
        }
    }

    /// The type of `value`, of type `given`, with the items that `target` takes apart at
    /// the types their names have ([`Self::rebound_type`]): `size, end = 0, None`.
    fn rebound_items(&mut self, target: &Expr, (value, given): (Option<&Expr>, TypeId)) -> TypeId {
        let targets = match target {
            Expr::Name(name) => {
                let puts = self.scope.puts.get(name.id.as_str()).cloned();
                return self.rebound_type((value, given), puts.as_ref(), self.span(name.range));
            }
            Expr::Tuple(tuple) => &tuple.elts,
            Expr::List(list) => &list.elts,
            _ => return given,
        };
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(given).cloned().filter(|ty| matches!(ty, Type::Tuple(items) if items.len() == targets.len())) else {
            return given;
        };
        let written = value.and_then(Expr::as_tuple_expr).filter(|tuple| tuple.elts.len() == targets.len());
        let rebound = targets.iter().zip(&items).enumerate().map(|(index, (each, item))| self.rebound_items(each, (written.map(|tuple| &tuple.elts[index]), *item))).collect::<Vec<_>>();
        if rebound == items { given } else { self.intern_type(Type::Tuple(rebound)) }
    }

    /// The type of a comprehension with items that `ty` has no type for.
    fn comprehension_type(&mut self, value: &Expr, span: Span) -> Option<TypeId> {
        let ty = match value {
            Expr::ListComp(list) => Type::List(self.put_type(&list.elt, span)),
            Expr::SetComp(set) => Type::Set(self.put_type(&set.elt, span)),
            Expr::DictComp(dict) => Type::Dict(self.put_type(dict.key.as_ref()?, span), self.put_type(&dict.value, span)),
            _ => return None,
        };
        Some(self.intern_type(ty))
    }

    /// Whether a value of type `given` is stored in a variable of type `slot` as it is or
    /// with its items as those of the variable's containers.
    fn is_stored_as(&mut self, given: TypeId, slot: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        match (types.get(given).cloned(), types.get(slot).cloned()) {
            (Some(Type::List(item)), Some(Type::List(wanted))) | (Some(Type::Set(item)), Some(Type::Set(wanted))) => self.is_stored_as(item, wanted),
            (Some(Type::Dict(key, item)), Some(Type::Dict(wanted_key, wanted))) => self.is_stored_as(key, wanted_key) && self.is_stored_as(item, wanted),
            _ => self.is_value_of(given, slot),
        }
    }

    /// Add `put` to the types that a container holds, where none of them holds it.
    fn add_put(&mut self, held: &mut Vec<TypeId>, put: Option<TypeId>) {
        if let Some(ty) = put
            && !held.clone().into_iter().any(|known| self.is_value_of(ty, known))
        {
            held.push(ty);
        }
    }

    /// The type of `value`, stored under a key of a display: an empty container is of
    /// what `puts` put in the containers of the display.
    fn stored_display_type(&mut self, value: &Expr, puts: &[Put], span: Span) -> Option<TypeId> {
        let Some(empty) = self.empty_container(value) else {
            return self.display_item_type(value);
        };
        let inside = puts.iter().filter_map(|put| if let Put::Inside(_, inner) = put { Some(inner.as_ref()) } else { None }).collect::<Vec<_>>();
        self.filled_type(&empty, &inside, span)
    }

    /// The kind of container that `value` makes empty.
    fn empty_container(&self, value: &Expr) -> Option<EmptyContainer> {
        match value {
            Expr::List(list) if list.elts.is_empty() => return Some(EmptyContainer::List),
            Expr::Dict(dict) if dict.items.is_empty() => return Some(EmptyContainer::Dict),
            _ => {}
        }
        let Expr::Call(call) = value else {
            return None;
        };
        let args = call.arguments.args.as_ref();
        if let Some(class) = self.py_collection_class_of(&call.func) {
            let factory = match (class, args) {
                (PyCollectionClass::DefaultDict, [factory]) => Some(factory.clone()),
                (PyCollectionClass::DefaultDict, _) => return None,
                (_, []) => None,
                _ => return None,
            };
            return Some(EmptyContainer::Collection(class, factory));
        }
        let Expr::Name(name) = call.func.as_ref() else {
            return None;
        };
        if !args.is_empty() || !call.arguments.keywords.is_empty() || self.program_binds_name(name.id.as_str()) {
            return None;
        }
        self.empty_of_class(&call.func)
    }

    /// The kind of container that calling `class` without an argument makes.
    fn empty_of_class(&self, class: &Expr) -> Option<EmptyContainer> {
        if let Some(collection) = self.py_collection_class_of(class) {
            return (collection != PyCollectionClass::DefaultDict).then_some(EmptyContainer::Collection(collection, None));
        }
        match class {
            Expr::Name(name) if !self.program_binds_name(name.id.as_str()) => match name.id.as_str() {
                "list" => Some(EmptyContainer::List),
                "set" => Some(EmptyContainer::Set),
                "dict" => Some(EmptyContainer::Dict),
                _ => None,
            },
            _ => None,
        }
    }

    /// The type of a container of kind `kind` that `puts` fill.
    fn filled_type(&mut self, kind: &EmptyContainer, puts: &[&Put], span: Span) -> Option<TypeId> {
        let (mut items, mut keys, mut values, mut inside) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut made = None;
        for put in puts {
            match put {
                Put::Item(item) => items.push(self.put_type(item, span)),
                Put::Items(all) => match kind {
                    EmptyContainer::Dict | EmptyContainer::Collection(PyCollectionClass::DefaultDict | PyCollectionClass::OrderedDict, _) => {
                        let (key, value) = self.put_entries(all, span);
                        keys.push(key);
                        values.push(value);
                    }
                    _ => items.push(self.put_items(all, span)),
                },
                Put::Entry(key, value) | Put::Combined(key, value) => {
                    keys.push(self.put_type(key, span));
                    match self.empty_container(value) {
                        Some(empty) => made = Some(empty),
                        None => values.push(self.put_type(value, span)),
                    }
                }
                Put::Inside(key, inner) => {
                    keys.extend(key.as_ref().map(|written| self.put_type(written, span)));
                    inside.push(inner.as_ref());
                }
                Put::Whole(_) | Put::Part(_) | Put::Into(_) | Put::Among(_) => {}
            }
        }
        let ty = match kind {
            EmptyContainer::List => {
                // `rows[0] = row` and `rows[0].append(line)`: the key is a position.
                items.extend(values);
                items.extend(self.inner_type(made, &inside, span));
                Type::List(self.put_union(items, span)?)
            }
            EmptyContainer::Set => Type::Set(self.put_union(items, span)?),
            EmptyContainer::Dict => {
                values.extend(self.inner_type(made, &inside, span));
                Type::Dict(self.put_union(keys, span)?, self.put_union(values, span)?)
            }
            EmptyContainer::Collection(class, factory) => {
                let args = match class {
                    PyCollectionClass::Deque => {
                        items.extend(values);
                        vec![self.put_union(items, span)?]
                    }
                    PyCollectionClass::Counter => {
                        items.extend(keys);
                        vec![self.put_union(items, span)?]
                    }
                    PyCollectionClass::OrderedDict => {
                        values.extend(self.inner_type(made, &inside, span));
                        vec![self.put_union(keys, span)?, self.put_union(values, span)?]
                    }
                    PyCollectionClass::DefaultDict => {
                        let maker = factory.as_ref()?;
                        let value = match self.empty_of_class(maker) {
                            Some(empty) => self.inner_type(Some(empty), &inside, span).or_else(|| values.first().copied()),
                            None => self.factory_type(maker, span),
                        };
                        vec![self.put_union(keys, span)?, value?]
                    }
                };
                return Some(self.py_collection_type(*class, args));
            }
        };
        Some(self.intern_type(ty))
    }

    /// The type of the containers in another: of the kind `made`, filled by `inside`.
    /// Without a kind the puts say it: `d[k].append(v)` is of a list.
    fn inner_type(&mut self, made: Option<EmptyContainer>, inside: &[&Put], span: Span) -> Option<TypeId> {
        self.filled_type(&made?, inside, span)
    }

    /// What a `defaultdict` makes with `factory`, which makes no container.
    fn factory_type(&mut self, factory: &Expr, span: Span) -> Option<TypeId> {
        match factory {
            Expr::Lambda(lambda) => Some(self.put_type(&lambda.body, span)),
            Expr::Name(name) => {
                let ty = self.annotation_to_hir(factory).ok()?;
                let is_builtin = !self.program_binds_name(name.id.as_str()) && matches!(name.id.as_str(), "int" | "float" | "str" | "bool");
                let is_class = matches!(self.items.get(name.id.as_str()).map(|item| self.item_ref(*item)), Some(Item::Class(_)));
                (is_builtin || is_class).then_some(ty)
            }
            _ => None,
        }
    }

    /// The type of a value that is put in a container, `Any` for one that `ty` has
    /// no type for.
    fn put_type(&mut self, value: &Expr, span: Span) -> TypeId {
        self.display_item_type(value).unwrap_or_else(|| self.put_unknown(span))
    }

    /// The type of the items of `all`, an iterable whose items are put in a container.
    fn put_items(&mut self, all: &Expr, span: Span) -> TypeId {
        let item = match all {
            Expr::Generator(generator) => self.display_item_type(&generator.elt),
            _ => self.display_item_type(all).and_then(|ty| self.iter_item_type(ty, span).ok().flatten()),
        };
        item.unwrap_or_else(|| self.put_unknown(span))
    }

    /// The types of the keys and of the values of `all`, a mapping whose entries are
    /// put in another.
    fn put_entries(&mut self, all: &Expr, span: Span) -> (TypeId, TypeId) {
        let given = self.display_item_type(all);
        let entries = given.and_then(|ty| match self.ctx.krate.types.get(ty) {
            Some(&Type::Dict(key, value)) => Some((key, value)),
            _ => self.py_collection_of(ty).map(|held| (held.first, held.value)),
        });
        entries.unwrap_or_else(|| {
            let any = self.put_unknown(span);
            (any, any)
        })
    }

    /// The type of what `ty` knows nothing of.
    fn put_unknown(&mut self, span: Span) -> TypeId {
        self.python_value(smelt_hir::ErasureReason::UnfilledGeneric, span, "an item of no known type")
    }

    /// The type that holds a value of each of `types`; `None` for none.
    fn put_union(&mut self, types: Vec<TypeId>, span: Span) -> Option<TypeId> {
        if let Some(&any) = types.iter().find(|&&ty| self.is_python_value(ty)) {
            return Some(any);
        }
        if types.is_empty() { None } else { self.union_from_types(types, span).ok() }
    }
}
