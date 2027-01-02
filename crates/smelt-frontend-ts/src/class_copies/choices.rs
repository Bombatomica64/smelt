//! Calls that may give a function one of several classes.
//!
//! ```ts
//! const made = [A, B].map(Tagged);
//! ```
//!
//! No name says which class such a call gives, but the program says which can reach it:
//! here those of the list. The function gets a copy for each of them, and itself asks
//! which one it was given, as a port writes it:
//!
//! ```ts
//! function Tagged(Base: any): any {
//!   if (Base === A) return Tagged_A();
//!   if (Base === B) return Tagged_B();
//!   throw new TypeError("..");             // in place of `class extends Base`
//! }
//! ```
//!
//! [`Search::find_choices`] follows an argument back to what it can be: through
//! conditions, variables, the calls of the function around it, lists and what other
//! functions answer. Where that ends at a value nothing is known of, it can be each
//! class that the program uses as a value in a place that is not followed.

use oxc::semantic::Reference;
use oxc::span::GetSpan as _;

use super::{
    Argument, ArrowFunctionExpression, AstKind, BindingPattern, CallExpression, Expression, Given,
    HashMap, HashSet, IdentifierReference, Maker, NodeId, Place, Search, SymbolId, Value, place,
};

/// The methods of a list that call what they are given with each item first.
const CALLS_WITH_ITEMS: [&str; 10] = [
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "some",
];

/// The methods of a list that answer one of its items.
const ANSWERS_ITEM: [&str; 5] = ["at", "find", "findLast", "pop", "shift"];

/// The methods of a list that answer a list of its items.
const ANSWERS_ITEMS: [&str; 7] = [
    "filter",
    "reverse",
    "slice",
    "sort",
    "toReversed",
    "toSorted",
    "values",
];

/// The methods of a list that add what they are given.
const ADDS: [&str; 2] = ["push", "unshift"];

/// The functions of `Object` that only read what they are given, or keep it from
/// changing.
const READS: [&str; 15] = [
    "entries",
    "freeze",
    "fromEntries",
    "getOwnPropertyDescriptor",
    "getOwnPropertyDescriptors",
    "getOwnPropertyNames",
    "getOwnPropertySymbols",
    "getPrototypeOf",
    "hasOwn",
    "is",
    "isExtensible",
    "isFrozen",
    "isSealed",
    "keys",
    "values",
];

/// Where a function gets what it is given.
#[derive(Clone, Copy)]
enum Site<'p> {
    /// From this call, in this module.
    Call(usize, &'p CallExpression<'p>),
    /// From the list whose method it is given to, in this module.
    Items(usize, &'p Expression<'p>),
}

/// Who gives the functions of the program what they are given.
#[derive(Default)]
struct Uses<'p> {
    /// Where each function is called.
    sites: HashMap<Maker, Vec<Site<'p>>>,
    /// The functions something else may call.
    loose: HashSet<Maker>,
    /// The functions that another one answers, each with where what it answered is given
    /// a class.
    answered: Vec<(Maker, Site<'p>)>,
}

/// A question: what `expression` of the module can be, or an item of it.
#[derive(Clone, Copy)]
struct Ask<'p> {
    /// The module.
    unit: usize,
    /// The expression.
    expression: &'p Expression<'p>,
    /// Whether an item or a property of it is meant.
    is_item: bool,
}

/// The classes that something can be.
#[derive(Default)]
struct Reach {
    /// Those known.
    classes: Vec<Given>,
    /// Whether it can also be what nothing is known of.
    is_open: bool,
}

impl Reach {
    /// Adds `class`.
    fn add(&mut self, class: Given) {
        if !self.classes.contains(&class) {
            self.classes.push(class);
        }
    }

    /// Adds `class`, if it is known.
    fn add_known(&mut self, class: Option<Given>) {
        match class {
            Some(class) => self.add(class),
            None => self.is_open = true,
        }
    }
}

impl<'p> Search<'_, 'p> {
    /// Finds who gives each function what it is given.
    fn find_uses(&self) -> Uses<'p> {
        let mut uses = Uses::default();
        for (index, unit) in self.units.iter().enumerate() {
            for &call in &unit.calls {
                if let Some(called) = self.function_of(index, call) {
                    let sites = uses.sites.entry(called.maker).or_default();
                    sites.push(Site::Call(index, call));
                }
            }
            for node in unit.semantic.nodes().iter() {
                if let AstKind::CallExpression(call) = node.kind()
                    && let Some(answered) = self.answered_by(index, call)
                {
                    self.use_answer(index, node.id(), answered, &mut uses);
                    continue;
                }
                let function = match node.kind() {
                    AstKind::IdentifierReference(name) => match self.named(index, name) {
                        Some(Value::Function(function)) => function,
                        _ => continue,
                    },
                    AstKind::Function(function) if function.is_expression() => {
                        (index, function.span.start)
                    }
                    AstKind::ArrowFunctionExpression(arrow) => (index, arrow.span.start),
                    _ => continue,
                };
                self.use_at(index, node.id(), function, &mut uses);
            }
        }
        uses
    }

    /// The function that makes a class from a class which `call` of the module `unit`
    /// answers.
    fn answered_by(&self, unit: usize, call: &'p CallExpression<'p>) -> Option<Maker> {
        let Value::Function(function) = self.value(unit, &call.callee)? else {
            return None;
        };
        let [answer] = self.function(function)?.answers.as_slice() else {
            return None;
        };
        let maker = (function.0, answer.get_inner_expression().span().start);
        self.function(maker)?.within?;
        self.makers.contains_key(&maker).then_some(maker)
    }

    /// Adds what the code around `node` of the module `unit`, which is `function`, does
    /// with it.
    fn use_answer(&self, unit: usize, node: NodeId, function: Maker, uses: &mut Uses<'p>) {
        let Some(module) = self.unit(unit) else {
            return;
        };
        let mut nodes = Vec::from([node]);
        while let Some(held_at) = nodes.pop() {
            let (around, parent) = module.around(held_at);
            match parent {
                AstKind::CallExpression(call) if call.callee.span() == around => {
                    uses.answered.push((function, Site::Call(unit, call)));
                }
                AstKind::CallExpression(call) if let Some(list) = items_given(call, around) => {
                    uses.answered.push((function, Site::Items(unit, list)));
                }
                AstKind::VariableDeclarator(held)
                    if let Some(symbol) = module.constant(&held.id) =>
                {
                    let references = module.semantic.symbol_references(symbol);
                    nodes.extend(references.map(Reference::node_id));
                }
                _ => {
                    uses.loose.insert(function);
                }
            }
        }
    }

    /// Adds what the mention `node` of `function` in the module `unit` does with it.
    fn use_at(&self, unit: usize, node: NodeId, function: Maker, uses: &mut Uses<'p>) {
        let Some(module) = self.unit(unit) else {
            return;
        };
        let (around, parent) = module.around(node);
        let is_followed = match parent {
            AstKind::CallExpression(call) if call.callee.span() == around => true,
            AstKind::CallExpression(call) => {
                let list = items_given(call, around);
                if let Some(list) = list {
                    let sites = uses.sites.entry(function).or_default();
                    sites.push(Site::Items(unit, list));
                }
                list.is_some()
            }
            // Its name is asked where it is read.
            AstKind::VariableDeclarator(held) => {
                matches!(held.id, BindingPattern::BindingIdentifier(_))
                    && self.function(function).is_some()
            }
            AstKind::ExportSpecifier(_)
            | AstKind::ExportDefaultDeclaration(_)
            | AstKind::TSTypeQuery(_) => true,
            // The call that gives it its classes is known by the one before.
            _ => self
                .function(function)
                .is_some_and(|own| own.within.is_some()),
        };
        if !is_followed {
            uses.loose.insert(function);
        }
    }

    /// Finds the copies that the functions which something else reads, and the calls that
    /// no name says the class of, may ask for.
    pub(super) fn find_choices(&mut self) {
        let mut read: Vec<_> = (self.makers.iter())
            .filter(|(_, making)| making.is_read)
            .map(|(maker, _)| *maker)
            .collect();
        if read.is_empty() {
            return;
        }
        read.sort_unstable();
        let uses = self.find_uses();
        let mut asked: Vec<(Maker, Option<Site<'p>>)> = Vec::new();
        for maker in read {
            let sites = uses.sites.get(&maker).into_iter().flatten();
            asked.extend(
                sites
                    .filter(|site| matches!(site, Site::Items(..)))
                    .map(|site| (maker, Some(*site))),
            );
            let answered = uses.answered.iter().filter(|(of, _)| *of == maker);
            asked.extend(answered.map(|(_, site)| (maker, Some(*site))));
            if uses.loose.contains(&maker) {
                asked.push((maker, None));
            }
        }
        loop {
            let calls = std::mem::take(&mut self.unfollowed);
            asked.extend(
                calls
                    .into_iter()
                    .map(|(maker, unit, call)| (maker, Some(Site::Call(unit, call)))),
            );
            let Some((maker, site)) = asked.pop() else {
                break;
            };
            self.choose(maker, site, &uses);
        }
        // A function that cannot tell each class it may be given says so when it is
        // compiled (`Self::endless`), or keeps the class it cannot write.
        for maker in self.endless.iter().chain(&self.untold) {
            self.choices.remove(maker);
        }
    }

    /// Adds the copies that `maker` chooses among where it is called from `site`, or from
    /// anywhere.
    fn choose(&mut self, maker: Maker, site: Option<Site<'p>>, uses: &Uses<'p>) {
        let arms = self.arms(maker, site, uses, &mut Vec::new());
        let Some(arms) = arms else {
            self.choices.insert(maker, None);
            return;
        };
        if let Some(known) = self
            .choices
            .entry(maker)
            .or_insert_with(|| Some(Vec::new()))
        {
            for arm in arms {
                if !known.contains(&arm) {
                    known.push(arm);
                }
            }
        }
    }

    /// The copies of `maker` that a call from `site`, or from anywhere, may ask for.
    /// `None` where one cannot be written. The calls being followed are `open`.
    fn arms(
        &mut self,
        maker: Maker,
        site: Option<Site<'p>>,
        uses: &Uses<'p>,
        open: &mut Vec<Place>,
    ) -> Option<Vec<usize>> {
        // One that another function answers reads what that one was given.
        let is_answered = self.function(maker)?.within.is_some();
        let parameters = self.makers.get(&maker)?.parameters.clone();
        let mut given: Vec<Vec<(usize, Given)>> = Vec::from([Vec::new()]);
        for parameter in parameters {
            let mut reach = match site {
                Some(Site::Call(unit, call)) => {
                    self.argument(unit, call, parameter, false, uses, open)
                }
                Some(Site::Items(unit, list)) if parameter == 0 => {
                    let ask = Ask {
                        unit,
                        expression: list,
                        is_item: true,
                    };
                    self.reach(Vec::from([ask]), uses, open)
                }
                Some(Site::Items(..)) => Reach::default(),
                None => Reach {
                    is_open: true,
                    ..Reach::default()
                },
            };
            if self.endless.contains(&maker) {
                return None;
            }
            if reach.is_open {
                if self.a_made_class_escapes() {
                    self.untold.push(maker);
                    return None;
                }
                for class in self.classes_used_as_values()? {
                    reach.add(class);
                }
            }
            given = (given.iter())
                .flat_map(|known| {
                    reach.classes.iter().map(move |class| {
                        let mut all = known.clone();
                        all.push((parameter, class.clone()));
                        all
                    })
                })
                .collect();
        }
        (given.into_iter())
            .map(|given| self.copy_for(maker, given, HashSet::new(), is_answered))
            .collect()
    }

    /// What the argument `index` of `call` can be, or an item of it.
    fn argument(
        &mut self,
        unit: usize,
        call: &'p CallExpression<'p>,
        index: usize,
        is_item: bool,
        uses: &Uses<'p>,
        open: &mut Vec<Place>,
    ) -> Reach {
        let mut reach = Reach::default();
        match given_at(call, index) {
            Some(Ok(expression)) => {
                let ask = Ask {
                    unit,
                    expression,
                    is_item,
                };
                return self.reach(Vec::from([ask]), uses, open);
            }
            Some(Err(())) => reach.is_open = true,
            None => {}
        }
        reach
    }

    /// What the `asked` can be.
    fn reach(&mut self, mut asked: Vec<Ask<'p>>, uses: &Uses<'p>, open: &mut Vec<Place>) -> Reach {
        let mut reach = Reach::default();
        let mut seen = HashSet::new();
        while let Some(ask) = asked.pop() {
            let at = place(ask.expression);
            if !seen.insert((ask.unit, at, ask.is_item)) {
                continue;
            }
            let followed = if ask.is_item {
                self.follow_item(ask, uses, open, &mut asked, &mut reach)
            } else {
                self.follow_value(ask, uses, open, &mut asked, &mut reach)
            };
            reach.is_open |= followed.is_none();
        }
        reach
    }

    /// Asks what the value `ask` comes from, or adds the class it is. `None` where
    /// nothing is known of it.
    fn follow_value(
        &mut self,
        ask: Ask<'p>,
        uses: &Uses<'p>,
        open: &mut Vec<Place>,
        asked: &mut Vec<Ask<'p>>,
        reach: &mut Reach,
    ) -> Option<()> {
        let unit = ask.unit;
        let mut next = |expression: &'p Expression<'p>, is_item: bool| {
            asked.push(Ask {
                unit,
                expression,
                is_item,
            });
        };
        match ask.expression.get_inner_expression() {
            Expression::ConditionalExpression(either) => {
                next(&either.consequent, false);
                next(&either.alternate, false);
            }
            Expression::LogicalExpression(either) => {
                next(&either.left, false);
                next(&either.right, false);
            }
            Expression::SequenceExpression(all) => next(all.expressions.last()?, false),
            Expression::AssignmentExpression(write) if write.operator.is_assign() => {
                next(&write.right, false);
            }
            Expression::ComputedMemberExpression(item) => next(&item.object, true),
            Expression::ClassExpression(class) => {
                reach.add_known(self.given_class(unit, class, None));
            }
            Expression::Identifier(name) => {
                return self.follow_name(unit, name, false, uses, asked, reach);
            }
            Expression::StaticMemberExpression(member) => match self.value(unit, ask.expression) {
                Some(Value::Class(at, class)) => {
                    reach.add_known(self.given_class(at, class, None));
                }
                Some(_) => {}
                None => next(&member.object, true),
            },
            Expression::CallExpression(call) => {
                return self.follow_answer(unit, call, uses, open, asked, reach);
            }
            expression => return is_no_class(expression).then_some(()),
        }
        Some(())
    }

    /// Asks what `call` answers.
    fn follow_answer(
        &mut self,
        unit: usize,
        call: &'p CallExpression<'p>,
        uses: &Uses<'p>,
        open: &mut Vec<Place>,
        asked: &mut Vec<Ask<'p>>,
        reach: &mut Reach,
    ) -> Option<()> {
        if let Some((list, method)) = method_of(&call.callee)
            && ANSWERS_ITEM.contains(&method)
        {
            asked.push(Ask {
                unit,
                expression: list,
                is_item: true,
            });
            return Some(());
        }
        let maker = self.called_by(unit, call)?;
        if self.makers.contains_key(&maker) {
            return self.follow_made(maker, (Site::Call(unit, call), call), uses, open, reach);
        }
        let answers = self.function(maker)?.answers.clone();
        if answers.is_empty() {
            return None;
        }
        asked.extend(answers.into_iter().map(|expression| Ask {
            unit: maker.0,
            expression,
            is_item: false,
        }));
        Some(())
    }

    /// Adds the classes that `maker` makes, called from `site` by `call`.
    fn follow_made(
        &mut self,
        maker: Maker,
        (site, call): (Site<'p>, &'p CallExpression<'p>),
        uses: &Uses<'p>,
        open: &mut Vec<Place>,
        reach: &mut Reach,
    ) -> Option<()> {
        let at = place(call);
        if open.contains(&at) {
            self.endless.push(maker);
            return None;
        }
        open.push(at);
        let arms = self.arms(maker, Some(site), uses, open);
        open.pop();
        for copy in arms? {
            reach.add(self.answer(maker, Some(copy))?);
        }
        Some(())
    }

    /// Asks what an item of `ask` comes from. `None` where nothing is known of it.
    fn follow_item(
        &mut self,
        ask: Ask<'p>,
        uses: &Uses<'p>,
        open: &mut Vec<Place>,
        asked: &mut Vec<Ask<'p>>,
        reach: &mut Reach,
    ) -> Option<()> {
        let unit = ask.unit;
        let mut next = |expression: &'p Expression<'p>, is_item: bool| {
            asked.push(Ask {
                unit,
                expression,
                is_item,
            });
        };
        match ask.expression.get_inner_expression() {
            Expression::ArrayExpression(list) => {
                for item in &list.elements {
                    if let super::ArrayExpressionElement::SpreadElement(more) = item {
                        next(&more.argument, true);
                    } else if let Some(item) = item.as_expression() {
                        next(item, false);
                    }
                }
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    match property {
                        super::ObjectPropertyKind::ObjectProperty(own) => next(&own.value, false),
                        super::ObjectPropertyKind::SpreadProperty(more) => {
                            next(&more.argument, true);
                        }
                    }
                }
            }
            Expression::ConditionalExpression(either) => {
                next(&either.consequent, true);
                next(&either.alternate, true);
            }
            Expression::LogicalExpression(either) => {
                next(&either.left, true);
                next(&either.right, true);
            }
            Expression::Identifier(name) => {
                return self.follow_name(unit, name, true, uses, asked, reach);
            }
            Expression::CallExpression(call) => {
                let (list, method) = method_of(&call.callee)?;
                if ANSWERS_ITEMS.contains(&method) {
                    if matches!(list.get_inner_expression(), Expression::Identifier(name)
                        if name.name == "Object" && self.is_global(unit, name))
                    {
                        next(call.arguments.first()?.as_expression()?, true);
                    } else {
                        next(list, true);
                    }
                    return Some(());
                }
                if method != "map" {
                    return None;
                }
                let function = call.arguments.first()?.as_expression()?;
                let maker = self.maker_named(unit, function)?;
                if self.makers.contains_key(&maker) {
                    let site = (Site::Items(unit, list), &**call);
                    return self.follow_made(maker, site, uses, open, reach);
                }
                let answers = match (self.function(maker), function.get_inner_expression()) {
                    (Some(named), _) => named.answers.clone(),
                    (None, Expression::ArrowFunctionExpression(arrow)) => {
                        Vec::from([answer_of(arrow)?])
                    }
                    _ => Vec::new(),
                };
                if answers.is_empty() {
                    return None;
                }
                asked.extend(answers.into_iter().map(|expression| Ask {
                    unit: maker.0,
                    expression,
                    is_item: false,
                }));
            }
            _ => return None,
        }
        Some(())
    }

    /// Whether `name` of the module `unit` is a global.
    fn is_global(&self, unit: usize, name: &IdentifierReference<'_>) -> bool {
        self.unit(unit)
            .is_some_and(|unit| unit.symbol(name).is_none())
    }

    /// Asks what the name `name`, or an item of it, is given anywhere.
    fn follow_name(
        &self,
        unit: usize,
        name: &'p IdentifierReference<'p>,
        is_item: bool,
        uses: &Uses<'p>,
        asked: &mut Vec<Ask<'p>>,
        reach: &mut Reach,
    ) -> Option<()> {
        let Some(symbol) = self.unit(unit)?.symbol(name) else {
            match name.name.as_str() {
                "undefined" if !is_item => {}
                global if !is_item => reach.add(Given::Host(global.to_owned())),
                _ => return None,
            }
            return Some(());
        };
        let (unit, symbol) = self.declared(unit, symbol)?;
        let units = self.units;
        let module = units.get(unit)?;
        let (nodes, scoping) = (module.semantic.nodes(), module.semantic.scoping());
        let declared = scoping.symbol_declaration(symbol);
        let mut next = |expression: &'p Expression<'p>, is_list: bool| {
            asked.push(Ask {
                unit,
                expression,
                is_item: is_list,
            });
        };
        match nodes.kind(declared) {
            AstKind::Class(class) if !is_item => {
                reach.add_known(self.given_class(unit, class, None));
            }
            AstKind::Function(_) if !is_item => {}
            AstKind::VariableDeclarator(declarator) => {
                if !matches!(declarator.id, BindingPattern::BindingIdentifier(_)) {
                    return None;
                }
                if let Some(init) = &declarator.init {
                    next(init, is_item);
                } else if let AstKind::ForOfStatement(each) =
                    nodes.parent_kind(nodes.parent_id(declared))
                {
                    if is_item {
                        return None;
                    }
                    next(&each.right, true);
                }
            }
            AstKind::FormalParameter(parameter) => {
                let AstKind::FormalParameters(list) = nodes.parent_kind(declared) else {
                    return None;
                };
                if !matches!(parameter.pattern, BindingPattern::BindingIdentifier(_)) {
                    return None;
                }
                if let Some(default) = &parameter.initializer {
                    next(default, is_item);
                }
                let index = (list.items.iter()).position(|item| item.span == parameter.span)?;
                let function = nodes.kind(nodes.parent_id(nodes.parent_id(declared)));
                let maker = (unit, function.span().start);
                let sites = uses.sites.get(&maker).map_or(&[][..], Vec::as_slice);
                if uses.loose.contains(&maker)
                    || (sites.is_empty() && self.function(maker).is_none())
                {
                    return None;
                }
                for site in sites {
                    match site {
                        Site::Call(at, call) => {
                            if let Some(given) = given_at(call, index) {
                                asked.push(Ask {
                                    unit: *at,
                                    expression: given.ok()?,
                                    is_item,
                                });
                            }
                        }
                        Site::Items(at, list) if index == 0 && !is_item => asked.push(Ask {
                            unit: *at,
                            expression: list,
                            is_item: true,
                        }),
                        // The place of the item.
                        Site::Items(..) if index == 1 => {}
                        Site::Items(..) => return None,
                    }
                }
            }
            _ => return None,
        }
        self.follow_writes((unit, symbol), is_item, asked)
    }

    /// The binding that `symbol` of the module `unit` is, which may be one of another
    /// module.
    fn declared(&self, unit: usize, symbol: SymbolId) -> Option<(usize, SymbolId)> {
        let module = self.unit(unit)?;
        let scoping = module.semantic.scoping();
        if !scoping.symbol_flags(symbol).is_import() {
            return Some((unit, symbol));
        }
        let local = scoping.symbol_name(symbol);
        let declared = self.graph.imported_declaration(&module.key, local)?;
        let home = *self.by_key.get(&declared.module)?;
        let names = self.unit(home)?.semantic.scoping();
        let own = names.find_binding(names.root_scope_id(), declared.name.as_str().into())?;
        Some((home, own))
    }

    /// Asks what every other place writes to the binding `of`, or to an item of it.
    /// `None` where what reads it may write anything.
    fn follow_writes(
        &self,
        of: (usize, SymbolId),
        is_item: bool,
        asked: &mut Vec<Ask<'p>>,
    ) -> Option<()> {
        for (index, unit) in self.units.iter().enumerate() {
            let scoping = unit.semantic.scoping();
            let names = scoping.symbol_ids().filter(|symbol| {
                if index == of.0 {
                    return *symbol == of.1;
                }
                scoping.symbol_flags(*symbol).is_import()
                    && self.declared(index, *symbol) == Some(of)
            });
            for reference in names.flat_map(|symbol| unit.semantic.symbol_references(symbol)) {
                let (around, parent) = unit.around(reference.node_id());
                let mut next = |expression: &'p Expression<'p>, is_list: bool| {
                    asked.push(Ask {
                        unit: index,
                        expression,
                        is_item: is_list,
                    });
                };
                if reference.is_write() {
                    match parent {
                        AstKind::AssignmentExpression(write)
                            if write.operator.is_assign() && write.left.span() == around =>
                        {
                            next(&write.right, is_item);
                        }
                        _ => return None,
                    }
                } else if is_item && !reference.is_type() {
                    follow_item_writes(unit, (reference.node_id(), around, parent), &mut next)?;
                }
            }
        }
        Some(())
    }

    /// The function that `call` of the module `unit` calls, by its name or as what another
    /// call answered.
    fn called_by(&self, unit: usize, call: &'p CallExpression<'p>) -> Option<Maker> {
        if let Some(called) = self.function_of(unit, call) {
            return Some(called.maker);
        }
        match self.value(unit, &call.callee)? {
            Value::Call(at, outer) => self.answered_by(at, outer),
            _ => None,
        }
    }

    /// Whether a class that a function makes from a class goes where it is not followed.
    fn a_made_class_escapes(&self) -> bool {
        self.units.iter().enumerate().any(|(index, unit)| {
            unit.semantic.nodes().iter().any(|node| {
                let AstKind::CallExpression(call) = node.kind() else {
                    return false;
                };
                let makes = |maker: Option<Maker>| {
                    maker.is_some_and(|maker| self.makers.contains_key(&maker))
                };
                let is_class = makes(self.called_by(index, call));
                let is_list = method_of(&call.callee).is_some_and(|(_, method)| method == "map")
                    && (call.arguments.first())
                        .and_then(|function| function.as_expression())
                        .is_some_and(|function| makes(self.maker_named(index, function)));
                (is_class || is_list) && !self.stays(index, (node.id(), is_list))
            })
        })
    }

    /// The function that makes a class which `expression` of the module `unit` is.
    fn maker_named(&self, unit: usize, expression: &'p Expression<'p>) -> Option<Maker> {
        match self.value(unit, expression)? {
            Value::Function(maker) => Some(maker),
            Value::Call(at, call) => self.answered_by(at, call),
            _ => None,
        }
    }

    /// Whether everything that the class at `of` reaches, or the list of them, is
    /// followed or only asks what it is or has.
    fn stays(&self, unit: usize, of: (NodeId, bool)) -> bool {
        let Some(module) = self.unit(unit) else {
            return false;
        };
        let nodes = module.semantic.nodes();
        let (mut asked, mut seen) = (Vec::from([of]), HashSet::new());
        while let Some((node, is_list)) = asked.pop() {
            if !seen.insert((node, is_list)) {
                continue;
            }
            let (around, parent) = module.around(node);
            let above = nodes.parent_id(module.outermost(node));
            let named = |symbol: SymbolId, holds_list: bool| {
                let references = module.semantic.symbol_references(symbol);
                references.map(move |reference| (reference.node_id(), holds_list))
            };
            match parent {
                AstKind::VariableDeclarator(held) if let Some(name) = module.constant(&held.id) => {
                    let is_exported = matches!(
                        nodes.parent_kind(nodes.parent_id(above)),
                        AstKind::ExportDeclaration(_)
                    );
                    if is_exported {
                        return false;
                    }
                    asked.extend(named(name, is_list));
                }
                AstKind::ConditionalExpression(either) if either.test.span() == around => {}
                AstKind::ConditionalExpression(_) | AstKind::LogicalExpression(_) => {
                    asked.push((above, is_list));
                }
                // Such a function makes it part of what it answers itself.
                AstKind::ReturnStatement(_) | AstKind::ArrowFunctionExpression(_)
                    if (module.enclosing_function(node)).is_some_and(|function| {
                        let start = nodes.kind(function).span().start;
                        self.makers.contains_key(&(unit, start))
                    }) => {}
                AstKind::ForOfStatement(each) if is_list && each.right.span() == around => {
                    let super::ForStatementLeft::VariableDeclaration(one) = &each.left else {
                        return false;
                    };
                    let name = one
                        .declarations
                        .first()
                        .and_then(|one| module.constant(&one.id));
                    let Some(name) = name else {
                        return false;
                    };
                    asked.extend(named(name, false));
                }
                AstKind::ComputedMemberExpression(_) if is_list => asked.push((above, false)),
                AstKind::StaticMemberExpression(_) if is_list => {
                    let (at, used) = module.around(above);
                    if let AstKind::CallExpression(call) = used
                        && call.callee.span() == at
                    {
                        let function = call.arguments.first().and_then(Argument::as_expression);
                        let maker = function.and_then(|function| self.maker_named(unit, function));
                        if !maker.is_some_and(|maker| self.makers.contains_key(&maker)) {
                            return false;
                        }
                    }
                }
                // Another such function, which is asked what it is given.
                AstKind::CallExpression(call)
                    if call.callee.span() != around
                        && (self.called_by(unit, call))
                            .is_some_and(|maker| self.makers.contains_key(&maker)) => {}
                _ if !is_list && names_only(module, parent, around) => {}
                _ => return false,
            }
        }
        true
    }

    /// The classes that the program uses as values where that is not followed: what
    /// something nothing is known of can be. `None` where it can also be a class that a
    /// call makes, or one without a name.
    fn classes_used_as_values(&self) -> Option<Vec<Given>> {
        let mut used = Vec::new();
        for (index, unit) in self.units.iter().enumerate() {
            for node in unit.semantic.nodes().iter() {
                let class = match node.kind() {
                    AstKind::IdentifierReference(name) => match self.named(index, name) {
                        Some(Value::Class(at, class)) => (at, class),
                        _ => continue,
                    },
                    AstKind::Class(class) if class.is_expression() => {
                        // Each copy has its own.
                        let is_made = class.heritage.as_ref().is_some_and(|base| {
                            matches!(
                                self.value(index, &base.expression),
                                Some(Value::Parameter(..))
                            )
                        });
                        if is_made {
                            continue;
                        }
                        (index, class)
                    }
                    _ => continue,
                };
                let (around, parent) = unit.around(node.id());
                if !names_only(unit, parent, around) {
                    used.push(class);
                }
            }
        }
        let mut classes = Reach::default();
        for (unit, class) in used {
            classes.add(self.given_class(unit, class, None)?);
        }
        Some(classes.classes)
    }
}

impl<'p> super::Unit<'p> {
    /// The last of the wrappers around `node` that mean the same (`(x)`, `x as T`, `x!`).
    fn outermost(&self, mut node: NodeId) -> NodeId {
        let nodes = self.semantic.nodes();
        while let parent = nodes.parent_id(node)
            && parent != node
            && matches!(
                nodes.kind(parent),
                AstKind::ParenthesizedExpression(_)
                    | AstKind::TSAsExpression(_)
                    | AstKind::TSSatisfiesExpression(_)
                    | AstKind::TSNonNullExpression(_)
                    | AstKind::TSTypeAssertion(_)
            )
        {
            node = parent;
        }
        node
    }

    /// The name that `pattern` declares, where nothing else writes it.
    fn constant(&self, pattern: &BindingPattern<'_>) -> Option<SymbolId> {
        let BindingPattern::BindingIdentifier(name) = pattern else {
            return None;
        };
        let symbol = name.symbol_id.get()?;
        (!self.semantic.scoping().symbol_is_mutated(symbol)).then_some(symbol)
    }

    /// Where `node` is with the wrappers around it, and what stands around those.
    fn around(&self, node: NodeId) -> (oxc::span::Span, AstKind<'p>) {
        let nodes = self.semantic.nodes();
        let node = self.outermost(node);
        (nodes.kind(node).span(), nodes.parent_kind(node))
    }
}

/// The list that `call` gives the items of to its argument at `at`, which it calls.
fn items_given<'p>(
    call: &'p CallExpression<'p>,
    at: oxc::span::Span,
) -> Option<&'p Expression<'p>> {
    let (list, method) = method_of(&call.callee)?;
    let is_called = CALLS_WITH_ITEMS.contains(&method)
        && call.arguments.first().is_some_and(|own| own.span() == at);
    is_called.then_some(list)
}

/// The object and the name of the method that `callee` names.
fn method_of<'p>(callee: &'p Expression<'p>) -> Option<(&'p Expression<'p>, &'p str)> {
    match callee.get_inner_expression() {
        Expression::StaticMemberExpression(member) => {
            Some((&member.object, member.property.name.as_str()))
        }
        _ => None,
    }
}

/// What `call` gives at `index`: an error where a spread argument says it.
fn given_at<'p>(
    call: &'p CallExpression<'p>,
    index: usize,
) -> Option<Result<&'p Expression<'p>, ()>> {
    let before = call.arguments.iter().take(index.saturating_add(1));
    if before.clone().any(Argument::is_spread) {
        return Some(Err(()));
    }
    Some(call.arguments.get(index)?.as_expression().ok_or(()))
}

/// Asks what the mention of a list or an object at `node` writes to an item of it.
fn follow_item_writes<'p>(
    unit: &super::Unit<'p>,
    (node, around, parent): (NodeId, oxc::span::Span, AstKind<'p>),
    next: &mut impl FnMut(&'p Expression<'p>, bool),
) -> Option<()> {
    match parent {
        AstKind::StaticMemberExpression(_) | AstKind::ComputedMemberExpression(_) => {
            let member = unit.outermost(node);
            let (at, used) = unit.around(unit.semantic.nodes().parent_id(member));
            match used {
                AstKind::AssignmentExpression(write) if write.left.span() == at => {
                    next(&write.right, false);
                }
                AstKind::CallExpression(call) if call.callee.span() == at => {
                    let (_, method) = method_of(&call.callee)?;
                    if ADDS.contains(&method) {
                        for argument in &call.arguments {
                            match argument {
                                Argument::SpreadElement(more) => next(&more.argument, true),
                                own => next(own.as_expression()?, false),
                            }
                        }
                    } else if matches!(method, "splice" | "fill" | "copyWithin") {
                        return None;
                    }
                }
                _ => {}
            }
        }
        AstKind::ForOfStatement(each) if each.right.span() == around => {}
        AstKind::SpreadElement(_)
        | AstKind::ExportSpecifier(_)
        | AstKind::TSTypeQuery(_)
        | AstKind::BinaryExpression(_)
        | AstKind::UnaryExpression(_) => {}
        AstKind::CallExpression(call) => {
            let (object, method) = method_of(&call.callee)?;
            if !matches!(object.get_inner_expression(), Expression::Identifier(name)
                if name.name == "Object" && unit.symbol(name).is_none())
            {
                return None;
            }
            let is_first = (call.arguments.first()).is_some_and(|first| first.span() == around);
            if method == "assign" && is_first {
                // It answers the object itself, which then has another name.
                let call_node = unit.semantic.nodes().parent_id(unit.outermost(node));
                let (_, used) = unit.around(call_node);
                if !matches!(used, AstKind::ExpressionStatement(_)) {
                    return None;
                }
                for from in call.arguments.iter().skip(1) {
                    next(from.as_expression()?, true);
                }
            } else if method != "assign" && !READS.contains(&method) {
                return None;
            }
        }
        _ => return None,
    }
    Some(())
}

/// The expression that `arrow` answers.
fn answer_of<'p>(arrow: &'p ArrowFunctionExpression<'p>) -> Option<&'p Expression<'p>> {
    match arrow
        .body
        .as_function_body()
        .map(|body| body.statements.as_slice())
    {
        None => arrow.body.as_expression(),
        Some([super::Statement::ReturnStatement(only)]) => only.argument.as_ref(),
        Some(_) => None,
    }
}

/// Whether `expression` never is a class.
const fn is_no_class(expression: &Expression<'_>) -> bool {
    matches!(
        expression,
        Expression::NullLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::NewExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
    )
}

/// Whether `parent` only asks what the class at `at` is or has: the class itself goes
/// nowhere from there.
fn names_only(unit: &super::Unit<'_>, parent: AstKind<'_>, at: oxc::span::Span) -> bool {
    match parent {
        AstKind::NewExpression(new) => new.callee.span() == at,
        AstKind::BinaryExpression(_)
        | AstKind::StaticMemberExpression(_)
        | AstKind::ComputedMemberExpression(_)
        | AstKind::Class(_)
        | AstKind::ExportSpecifier(_)
        | AstKind::ExportDefaultDeclaration(_)
        | AstKind::TSTypeQuery(_)
        | AstKind::ExpressionStatement(_) => true,
        AstKind::VariableDeclarator(held) => unit.constant(&held.id).is_some(),
        _ => false,
    }
}
