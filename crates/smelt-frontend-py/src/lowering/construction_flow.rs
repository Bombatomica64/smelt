// What building an instance does with one of its attributes.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Two questions need it: whether a base constructor looks at a value a subclass
// gives anew (`class_defaults.rs`), and whether an instance can be left without
// an attribute its class declares (`unset_attributes.rs`). Both are answered on
// the source, before any class is lowered, because a constructor lowered first
// has to agree with a class lowered last.
//
// The constructor's statements are followed in the order they run, from an
// instance that has no attribute. A branch joins what its sides leave, a loop
// may run no time, an `except` starts from any point of its `try`. A method the
// constructor calls on the instance is followed into, as are `super()` calls and
// properties.
//
// Code that is not followed may still look at the instance when it is given it:
// `register(self)`. Keeping the instance somewhere (`self.child.parent = self`)
// looks at nothing by itself, but any call after that may.

/// Whether the instance has the attribute, at one point of its construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Presence {
    /// It has not.
    Unset,
    /// It depends on the path taken.
    MaybeSet,
    /// It has.
    Set,
}

impl Presence {
    /// What holds where two paths meet; `None` is a path that does not arrive.
    fn meet(left: Option<Self>, right: Option<Self>) -> Option<Self> {
        match (left, right) {
            (Some(one), Some(other)) if one != other => Some(Self::MaybeSet),
            (one, other) => one.or(other),
        }
    }
}

/// What building an instance does with one of its attributes before the
/// constructor returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttributeUse {
    /// Nothing.
    Untouched,
    /// It is stored, always, and not read before.
    Stored,
    /// It may be read before it is stored, or is stored only on some paths.
    Observed,
}

/// One followed call: the class of the MRO that defines the function, its name,
/// what held when it was called, and the class whose constructor made the call.
type FollowedCall<'a> = (usize, &'a str, Presence, bool, usize);

/// The construction of an instance of one class, as far as one attribute goes.
struct Construction<'a> {
    /// The classes of the program.
    program: &'a ProgramClasses,
    /// The MRO of the instance's class.
    mro: Vec<&'a str>,
    /// The attribute.
    name: &'a str,
    /// Whether something may have looked for the attribute before it was there.
    observed: bool,
    /// Whether something other than the constructor may hold the instance.
    shared: bool,
    /// The class of the MRO whose `__init__` runs.
    initializing: usize,
    /// Whether an `__init__` the class inherits or calls does what only the
    /// instance itself can answer: it hands it out, asks for its class, or
    /// calls a method that a class below its own overrides.
    needs_instance: bool,
    /// The calls followed so far, with what each left.
    followed: HashMap<FollowedCall<'a>, Option<Presence>>,
    /// The calls being followed.
    active: Vec<(usize, &'a str)>,
}

/// The way one function takes through the construction.
struct FunctionFlow<'a, 'c> {
    /// The construction it is part of.
    construction: &'c mut Construction<'a>,
    /// The class of the MRO that defines the function.
    owner: usize,
    /// The function's name for the instance.
    receiver: &'a str,
    /// What holds here; `None` where nothing arrives.
    now: Option<Presence>,
    /// What holds at the `return`s so far.
    returned: Option<Presence>,
    /// What holds at the `break`s of the innermost loop so far.
    broken: Option<Presence>,
    /// Anything that held in the innermost `try` so far.
    passed: Option<Presence>,
}

/// Finds whether some code names `name`.
struct NameSearch<'a> {
    /// The name.
    name: &'a str,
    /// Whether it is there.
    found: bool,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for NameSearch<'_> {
    fn visit_expr(&mut self, expr: &'a Expr) {
        self.found |= expr_simple_name(expr) == Some(self.name);
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

/// Whether `function` is decorated with `name`, by any path (`abc.name`).
fn is_decorated_with(decorators: &[ruff_python_ast::Decorator], name: &str) -> bool {
    decorators.iter().any(|decorator| {
        let called = match &decorator.expression {
            Expr::Call(call) => call.func.as_ref(),
            other => other,
        };
        last_name(called) == Some(name)
    })
}

/// The last name of a dotted path.
fn last_name(path: &Expr) -> Option<&str> {
    match path {
        Expr::Name(name) => Some(name.id.as_str()),
        Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
        _ => None,
    }
}

/// Whether `function` is a property's getter or, with `setter`, its setter.
fn is_property_accessor(function: &StmtFunctionDef, setter: bool) -> bool {
    let names: &[&str] = if setter { &["setter"] } else { &["property", "cached_property"] };
    names.iter().any(|name| is_decorated_with(&function.decorator_list, name))
}

impl<'a> Construction<'a> {
    /// The construction of an instance of `class`.
    fn new(program: &'a ProgramClasses, class: &'a str, name: &'a str) -> Self {
        let mro = program.hierarchy().mro(class).iter().map(String::as_str).collect();
        Self { program, mro, name, observed: false, shared: false, initializing: 0, needs_instance: false, followed: HashMap::new(), active: Vec::new() }
    }

    /// Whether something that keeps the instance may call its methods unseen
    /// (`print` its `__repr__`).
    fn has_special_methods(&self) -> bool {
        self.mro.iter().filter_map(|class| self.program.sketches.get(*class)).any(|sketch| {
            sketch.functions.iter().any(|function| function.name.starts_with("__") && !matches!(function.name.as_str(), "__init__" | "__post_init__"))
        })
    }

    /// The function of the MRO from `first` on that `wanted` accepts.
    fn function(&self, first: usize, wanted: impl Fn(&StmtFunctionDef) -> bool) -> Option<(usize, &'a StmtFunctionDef)> {
        self.mro.iter().enumerate().skip(first).find_map(|(owner, class)| {
            let found = self.program.sketches.get(*class)?.functions.iter().rev().find(|function| wanted(function))?;
            Some((owner, found))
        })
    }

    /// Run the constructor the class at `first` of the MRO has, on an instance
    /// that holds `now`.
    fn initialize(&mut self, first: usize, now: Presence) -> Option<Presence> {
        for (owner, class) in self.mro.iter().enumerate().skip(first) {
            let Some(sketch) = self.program.sketches.get(*class) else {
                continue;
            };
            if let Some(initializer) = sketch.initializer() {
                let outer = std::mem::replace(&mut self.initializing, owner);
                let left = self.follow(owner, initializer, now);
                self.initializing = outer;
                return left;
            }
            // A dataclass's own stores every field.
            if sketch.is_dataclass {
                let is_field = self.mro.iter().skip(owner).find_map(|above| self.program.sketches.get(*above)?.fields.get(self.name)) == Some(&true);
                let built = if is_field { Presence::Set } else { now };
                let Some((definer, finish)) = self.function(0, |function| function.name.as_str() == "__post_init__") else {
                    return Some(built);
                };
                self.needs_instance |= definer < owner;
                let outer = std::mem::replace(&mut self.initializing, owner);
                let left = self.follow(definer, finish, built);
                self.initializing = outer;
                return left;
            }
        }
        Some(now)
    }

    /// Run `function`, of the class at `owner`, on an instance that holds `now`.
    fn follow(&mut self, owner: usize, function: &'a StmtFunctionDef, now: Presence) -> Option<Presence> {
        let name = function.name.as_str();
        let Some(receiver) = function.parameters.iter_non_variadic_params().next() else {
            return Some(now);
        };
        if self.active.contains(&(owner, name)) {
            return Some(now);
        }
        let call = (owner, name, now, self.shared, self.initializing);
        if let Some(&left) = self.followed.get(&call) {
            return left;
        }
        self.active.push((owner, name));
        let mut flow = FunctionFlow { construction: self, owner, receiver: receiver.parameter.name.as_str(), now: Some(now), returned: None, broken: None, passed: None };
        flow.run(&function.body);
        let mut left = Presence::meet(flow.now, flow.returned);
        if function.is_async || is_generator_function(function) {
            // Its body runs when something waits for it, or never.
            left = Presence::meet(left, Some(now));
        }
        self.active.pop();
        self.followed.insert(call, left);
        left
    }
}

impl<'a> FunctionFlow<'a, '_> {
    /// Run `suite`.
    fn run(&mut self, suite: &'a [Stmt]) {
        for stmt in suite {
            if self.now.is_none() {
                return;
            }
            ruff_python_ast::visitor::Visitor::visit_stmt(self, stmt);
        }
    }

    /// The instance now holds `now`.
    fn arrive(&mut self, now: Option<Presence>) {
        self.now = now;
        self.passed = Presence::meet(self.passed, now);
    }

    /// Something may look for the attribute.
    fn observe(&mut self) {
        self.construction.observed |= self.now.is_some_and(|now| now != Presence::Set);
    }

    /// Something may use the instance from now on.
    fn keep(&mut self) {
        self.construction.shared = true;
        self.ask_instance();
    }

    /// Something depends on which object the instance is, or on its class.
    fn ask_instance(&mut self) {
        self.construction.needs_instance |= self.construction.initializing > 0;
    }

    /// Something keeps the instance.
    fn share(&mut self) {
        self.keep();
        if self.construction.has_special_methods() {
            self.observe();
        }
    }

    /// Code that is not followed runs.
    fn run_unknown(&mut self) {
        if self.construction.shared {
            self.observe();
        }
    }

    /// Whether `expr` is the instance.
    fn is_receiver(&self, expr: &Expr) -> bool {
        expr_simple_name(expr) == Some(self.receiver)
    }

    /// Call `function` of the class at `owner` on the instance.
    fn call_function(&mut self, owner: usize, function: &'a StmtFunctionDef) {
        self.construction.needs_instance |= owner < self.construction.initializing;
        if ["staticmethod", "classmethod"].iter().any(|kind| is_decorated_with(&function.decorator_list, kind)) {
            self.run_unknown();
            return;
        }
        if let Some(now) = self.now {
            let left = self.construction.follow(owner, function, now);
            self.arrive(left);
        }
    }

    /// Call the method `name` that the MRO has from `first` on.
    fn call_method(&mut self, first: usize, name: &str) {
        if name == "__init__" {
            if let Some(now) = self.now {
                let left = self.construction.initialize(first, now);
                self.arrive(left);
            }
            return;
        }
        match self.construction.function(first, |function| function.name.as_str() == name) {
            Some((owner, function)) => self.call_function(owner, function),
            None => self.run_unknown(),
        }
    }

    /// Read the attribute `member` of the instance, which its class may answer
    /// for with a value the class of the constructor does not have.
    fn look_up(&mut self, member: &str) {
        let program = self.construction.program;
        let giver = |position: usize| self.construction.mro.get(position).and_then(|class| program.value_giver(class, member));
        if self.construction.mro.first().is_some_and(|class| program.is_live(class, member)) && giver(0) != giver(self.construction.initializing) {
            self.ask_instance();
        }
    }

    /// Read, store or delete the attribute `attribute` of the instance.
    fn use_attribute(&mut self, attribute: &ruff_python_ast::ExprAttribute) {
        let member = attribute.attr.as_str();
        let is_store = matches!(attribute.ctx, ruff_python_ast::ExprContext::Store);
        if !is_store {
            self.look_up(member);
        }
        if member == self.construction.name {
            match attribute.ctx {
                ruff_python_ast::ExprContext::Store => self.arrive(Some(Presence::Set)),
                ruff_python_ast::ExprContext::Del => self.arrive(Some(Presence::Unset)),
                ruff_python_ast::ExprContext::Load | ruff_python_ast::ExprContext::Invalid => self.observe(),
            }
            return;
        }
        if let Some((owner, accessor)) = self.construction.function(0, |function| function.name.as_str() == member && is_property_accessor(function, is_store)) {
            self.call_function(owner, accessor);
        } else if is_store && self.construction.function(0, |function| function.name.as_str() == member && is_property_accessor(function, false)).is_some() {
            // The class of the instance has a property without a setter.
            self.ask_instance();
        } else if !is_store
            && let Some((owner, method)) = self.construction.function(0, |function| function.name.as_str() == member)
        {
            // The bound method, which something may call from now on.
            let now = self.now;
            self.call_function(owner, method);
            self.now = now;
            self.keep();
        } else if member == "__class__" {
            self.ask_instance();
        }
    }

    /// Evaluate the arguments of `call`, and whether the instance is one.
    fn visit_call_arguments(&mut self, call: &'a ruff_python_ast::ExprCall) -> bool {
        let mut is_given = false;
        for argument in call.arguments.iter_source_order() {
            let value = argument.value();
            if self.is_receiver(value) {
                is_given = true;
            } else {
                ruff_python_ast::visitor::Visitor::visit_expr(self, value);
            }
        }
        is_given
    }

    /// Run the call `call`.
    fn visit_call(&mut self, call: &'a ruff_python_ast::ExprCall) {
        let Expr::Attribute(callee) = call.func.as_ref() else {
            ruff_python_ast::visitor::Visitor::visit_expr(self, &call.func);
            let is_given = self.visit_call_arguments(call);
            if expr_simple_name(&call.func).is_some_and(|name| matches!(name, "type" | "isinstance" | "issubclass" | "id" | "callable")) {
                if is_given {
                    self.ask_instance();
                }
                return;
            }
            if is_given {
                self.observe();
                self.share();
            }
            self.run_unknown();
            return;
        };
        let member = callee.attr.as_str();
        if self.is_receiver(&callee.value) {
            if self.visit_call_arguments(call) {
                self.share();
            }
            // A field may hold what is called.
            if member == self.construction.name {
                self.observe();
            }
            self.call_method(0, member);
            return;
        }
        if ModuleBuilder::super_receiver_method(call).is_some() {
            if self.visit_call_arguments(call) {
                self.share();
            }
            self.call_method(self.owner.saturating_add(1), member);
            return;
        }
        // `Base.__init__(self, ..)`
        let named = last_name(&callee.value).and_then(|class| self.construction.mro.iter().position(|above| bare_class_name(above) == class));
        if let Some(first) = named
            && call.arguments.args.first().is_some_and(|argument| self.is_receiver(argument))
        {
            self.visit_call_arguments(call);
            self.call_method(first, member);
            return;
        }
        ruff_python_ast::visitor::Visitor::visit_expr(self, &callee.value);
        if self.visit_call_arguments(call) {
            // A container keeps it; a method of the program may do anything.
            if self.construction.program.sketches.values().any(|sketch| sketch.has_function(member)) {
                self.observe();
            }
            self.share();
        }
        self.run_unknown();
    }

    /// Evaluate `parts`, of which every one after the first may be left out.
    fn visit_short_circuit(&mut self, parts: impl IntoIterator<Item = &'a Expr>) {
        for (position, part) in parts.into_iter().enumerate() {
            let before = self.now;
            ruff_python_ast::visitor::Visitor::visit_expr(self, part);
            if position > 0 {
                self.now = Presence::meet(before, self.now);
            }
        }
    }

    /// Evaluate a comprehension of `generators` that makes `elements`.
    fn run_comprehension(&mut self, generators: &'a [ruff_python_ast::Comprehension], elements: &[&'a Expr]) {
        for (position, generator) in generators.iter().enumerate() {
            let before = self.now;
            ruff_python_ast::visitor::Visitor::visit_expr(self, &generator.iter);
            for test in &generator.ifs {
                ruff_python_ast::visitor::Visitor::visit_expr(self, test);
            }
            if position > 0 {
                self.now = Presence::meet(before, self.now);
            }
        }
        let before = self.now;
        for element in elements {
            ruff_python_ast::visitor::Visitor::visit_expr(self, element);
        }
        self.now = Presence::meet(before, self.now);
    }

    /// Run a loop whose `body` may run no time, or with `is_endless` until a
    /// `break`; `orelse` runs when it ends by itself.
    fn run_loop(&mut self, body: &'a [Stmt], orelse: &'a [Stmt], is_endless: bool) {
        let outer = self.broken.take();
        let before = self.now;
        self.run(body);
        // What a later turn sees.
        self.now = Presence::meet(before, Presence::meet(self.now, self.broken));
        if self.now != before {
            self.run(body);
            self.now = Presence::meet(before, self.now);
        }
        if is_endless {
            self.now = None;
        } else {
            self.run(orelse);
        }
        self.now = Presence::meet(self.now, self.broken);
        self.broken = outer;
    }

    /// Run a `try`.
    fn run_try(&mut self, stmt: &'a StmtTry) {
        let outer = std::mem::replace(&mut self.passed, self.now);
        self.run(&stmt.body);
        let raised = self.passed;
        self.run(&stmt.orelse);
        let mut left = self.now;
        for handler in &stmt.handlers {
            let ExceptHandler::ExceptHandler(clause) = handler;
            self.now = raised;
            self.run(&clause.body);
            left = Presence::meet(left, self.now);
        }
        // Where the `finally` block starts from after an exception or a `return`.
        self.now = self.passed;
        self.run(&stmt.finalbody);
        self.now = left;
        self.run(&stmt.finalbody);
        self.passed = Presence::meet(outer, self.passed);
    }

    /// Run a `with`.
    fn run_with(&mut self, stmt: &'a StmtWith) {
        let mut swallows = false;
        for item in &stmt.items {
            ruff_python_ast::visitor::Visitor::visit_expr(self, &item.context_expr);
            if let Some(target) = &item.optional_vars {
                ruff_python_ast::visitor::Visitor::visit_expr(self, target);
            }
            let manager = match &item.context_expr {
                Expr::Call(call) => last_name(&call.func),
                _ => None,
            };
            swallows |= manager.is_some_and(|name| self.construction.program.may_swallow(name));
        }
        let outer = std::mem::replace(&mut self.passed, self.now);
        self.run(&stmt.body);
        if swallows {
            self.now = Presence::meet(self.now, self.passed);
        }
        self.passed = Presence::meet(outer, self.passed);
    }

    /// Run the `if` statement `stmt`.
    fn run_if(&mut self, stmt: &'a StmtIf) {
        ruff_python_ast::visitor::Visitor::visit_expr(self, &stmt.test);
        let mut otherwise = self.now;
        self.run(&stmt.body);
        let mut left = self.now;
        for clause in &stmt.elif_else_clauses {
            self.now = otherwise;
            if let Some(test) = &clause.test {
                ruff_python_ast::visitor::Visitor::visit_expr(self, test);
                otherwise = self.now;
            } else {
                otherwise = None;
            }
            self.run(&clause.body);
            left = Presence::meet(left, self.now);
        }
        self.now = Presence::meet(left, otherwise);
    }

    /// Run the `match` statement `stmt`.
    fn run_match(&mut self, stmt: &'a StmtMatch) {
        ruff_python_ast::visitor::Visitor::visit_expr(self, &stmt.subject);
        let mut otherwise = self.now;
        let mut left = None;
        for case in &stmt.cases {
            self.now = otherwise;
            if let Some(guard) = &case.guard {
                ruff_python_ast::visitor::Visitor::visit_expr(self, guard);
                otherwise = self.now;
            } else if case.pattern.is_irrefutable() {
                otherwise = None;
            }
            self.run(&case.body);
            left = Presence::meet(left, self.now);
        }
        self.now = Presence::meet(left, otherwise);
    }

    /// A function or class defined here keeps the instance when it names it.
    fn share_if_named(&mut self, visit: impl FnOnce(&mut NameSearch<'a>)) {
        let mut search = NameSearch { name: self.receiver, found: false };
        visit(&mut search);
        if search.found {
            self.keep();
        }
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for FunctionFlow<'a, '_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::If(branch) => self.run_if(branch),
            Stmt::Match(cases) => self.run_match(cases),
            Stmt::While(repeated) => {
                self.visit_expr(&repeated.test);
                let is_endless = matches!(repeated.test.as_ref(), Expr::BooleanLiteral(literal) if literal.value);
                self.run_loop(&repeated.body, &repeated.orelse, is_endless);
            }
            Stmt::For(repeated) => {
                self.visit_expr(&repeated.iter);
                let before = self.now;
                self.visit_expr(&repeated.target);
                self.now = Presence::meet(before, self.now);
                self.run_loop(&repeated.body, &repeated.orelse, false);
            }
            Stmt::Try(guarded) => self.run_try(guarded),
            Stmt::With(managed) => self.run_with(managed),
            Stmt::Return(ret) => {
                if let Some(value) = &ret.value {
                    self.visit_expr(value);
                }
                self.returned = Presence::meet(self.returned, self.now);
                self.now = None;
            }
            Stmt::Raise(_) => {
                ruff_python_ast::visitor::walk_stmt(self, stmt);
                self.now = None;
            }
            // `continue` leads to another turn or to the end: both see what it leaves.
            Stmt::Break(_) | Stmt::Continue(_) => {
                self.broken = Presence::meet(self.broken, self.now);
                self.now = None;
            }
            Stmt::Assign(assign) => {
                self.visit_expr(&assign.value);
                assign.targets.iter().for_each(|target| self.visit_expr(target));
            }
            // A declaration without a value stores nothing.
            Stmt::AnnAssign(assign) => {
                if let Some(value) = &assign.value {
                    self.visit_expr(value);
                    self.visit_expr(&assign.target);
                }
            }
            Stmt::AugAssign(update) => {
                if let Expr::Attribute(attribute) = update.target.as_ref()
                    && self.is_receiver(&attribute.value)
                {
                    self.look_up(attribute.attr.as_str());
                    if attribute.attr.as_str() == self.construction.name {
                        self.observe();
                    }
                }
                self.visit_expr(&update.value);
                self.visit_expr(&update.target);
            }
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => self.share_if_named(|search| ruff_python_ast::visitor::walk_stmt(search, stmt)),
            _ => ruff_python_ast::visitor::walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        if self.now.is_none() {
            return;
        }
        match expr {
            Expr::Attribute(attribute) if self.is_receiver(&attribute.value) => self.use_attribute(attribute),
            Expr::Call(call) => self.visit_call(call),
            Expr::Name(_) if self.is_receiver(expr) => self.share(),
            Expr::Lambda(_) => self.share_if_named(|search| ruff_python_ast::visitor::walk_expr(search, expr)),
            Expr::BoolOp(operation) => self.visit_short_circuit(&operation.values),
            Expr::If(choice) => {
                self.visit_expr(&choice.test);
                let before = self.now;
                self.visit_expr(&choice.body);
                let left = std::mem::replace(&mut self.now, before);
                self.visit_expr(&choice.orelse);
                self.now = Presence::meet(left, self.now);
            }
            Expr::ListComp(ruff_python_ast::ExprListComp { elt, generators, .. })
            | Expr::SetComp(ruff_python_ast::ExprSetComp { elt, generators, .. })
            | Expr::Generator(ruff_python_ast::ExprGenerator { elt, generators, .. }) => self.run_comprehension(generators, &[elt]),
            Expr::DictComp(comprehension) => {
                let elements = comprehension.key.iter().chain([&comprehension.value]).map(AsRef::as_ref).collect::<Vec<_>>();
                self.run_comprehension(&comprehension.generators, &elements);
            },
            _ => ruff_python_ast::visitor::walk_expr(self, expr),
        }
    }
}
