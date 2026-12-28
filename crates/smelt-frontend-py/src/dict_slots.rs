//! Slots declared `dict` that only ever hold one of its subclasses.
//!
//! `groups: dict[str, list[int]] = defaultdict(list)` declares what the readers of
//! `groups` may do with it, and yet `groups["new"].append(1)` works because the
//! value is a `defaultdict`. Every other use says so too: it prints as one. The
//! generated code has a type for each class, so the slot takes the type of the class
//! that all its values have, with the keys and the values it was declared with.
//!
//! Slots are the variables of a function or of the module, the attributes that a
//! method declares, and what a function returns. A slot that something else is
//! stored in keeps its declared type.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root runs this private module"
)]

use std::collections::HashMap;

use ruff_python_ast::{
    AtomicNodeIndex, Expr, ExprContext, ExprSubscript, Stmt, StmtAnnAssign, StmtFunctionDef,
    StmtGlobal, StmtNonlocal,
    visitor::{Visitor, walk_expr, walk_stmt},
};
use ruff_text_size::Ranged;

/// The subclasses of `dict` in `collections`.
const SUBCLASSES: [&str; 3] = ["defaultdict", "OrderedDict", "Counter"];

/// Give each such slot of the module `body` the type of what it holds.
pub(crate) fn declare_held_classes(body: &mut [Stmt]) {
    let mut held = Held::of(body);
    if held.names.is_empty() && !held.is_module_imported {
        return;
    }
    held.attributes = Stores::of(body, None).attributes;
    // What a function returns may come from another one.
    loop {
        let known = held.functions.len();
        held.scope(body, None);
        if held.functions.len() == known {
            break;
        }
    }
    held.module_variables(body);
}

/// A call that makes an instance of a subclass of `dict`.
#[derive(Clone)]
struct Made {
    /// The name of the class in `collections`.
    class: &'static str,
    /// The expression that names the class where the instance is made.
    written: Expr,
}

/// What the module says of the subclasses of `dict`.
#[derive(Default)]
struct Held {
    /// The classes imported by name, by that name.
    names: HashMap<String, &'static str>,
    /// Whether `collections` itself is imported.
    is_module_imported: bool,
    /// The values stored in each attribute of that name, `None` for a store of no one value.
    attributes: HashMap<String, Vec<Option<Expr>>>,
    /// The type that each function whose return type changed now returns.
    functions: HashMap<String, (Made, Expr)>,
}

impl Held {
    /// What the imports of `body` name.
    fn of(body: &[Stmt]) -> Self {
        let mut held = Self::default();
        for stmt in body {
            match stmt {
                Stmt::ImportFrom(import)
                    if import
                        .module
                        .as_ref()
                        .is_some_and(|module| module.as_str() == "collections") =>
                {
                    for alias in &import.names {
                        if let Some(class) = SUBCLASSES
                            .iter()
                            .find(|class| **class == alias.name.as_str())
                        {
                            held.names.insert(
                                alias.asname.as_ref().unwrap_or(&alias.name).to_string(),
                                class,
                            );
                        }
                    }
                }
                Stmt::Import(import) => {
                    held.is_module_imported |= import.names.iter().any(|alias| {
                        alias.name.as_str() == "collections" && alias.asname.is_none()
                    });
                }
                _ => {}
            }
        }
        held
    }

    /// The subclass of `dict` that `value` makes an instance of.
    fn made(&self, value: &Expr) -> Option<Made> {
        let Expr::Call(call) = value else { return None };
        let class = match call.func.as_ref() {
            Expr::Name(name) => match self.functions.get(name.id.as_str()) {
                Some((made, _)) => return Some(made.clone()),
                None => self.names.get(name.id.as_str()).copied()?,
            },
            Expr::Attribute(attribute)
                if self.is_module_imported
                    && attribute
                        .value
                        .as_name_expr()
                        .is_some_and(|name| name.id.as_str() == "collections") =>
            {
                SUBCLASSES
                    .into_iter()
                    .find(|class| *class == attribute.attr.as_str())?
            }
            _ => return None,
        };
        Some(Made {
            class,
            written: call.func.as_ref().clone(),
        })
    }

    /// The one class of every value of `values`.
    fn common(&self, values: &[Option<Expr>]) -> Option<Made> {
        let mut classes = values.iter().map(|value| self.made(value.as_ref()?));
        let first = classes.next()??;
        classes
            .all(|next| next.is_some_and(|made| made.class == first.class))
            .then_some(first)
    }

    /// Give the slots of one scope, the statements `body` of the module, a class or
    /// `function`, their types, and then those of the scopes in it.
    fn scope(&mut self, body: &mut [Stmt], function: Option<&StmtFunctionDef>) {
        let stores = Stores::of(body, function);
        self.statements(body, &|held, name| held.common(stores.names.get(name)?));
    }

    /// Give the slots that `body` declares their types; `variable` says what class
    /// each variable of the scope holds.
    fn statements(&mut self, body: &mut [Stmt], variable: &dyn Fn(&Self, &str) -> Option<Made>) {
        for stmt in body {
            match stmt {
                Stmt::AnnAssign(declared) if declared.value.is_some() => {
                    self.declaration(declared, variable);
                }
                Stmt::ClassDef(class) => self.scope(&mut class.body, None),
                Stmt::FunctionDef(function) => {
                    let signature = function.clone();
                    self.scope(&mut function.body, Some(&signature));
                    self.returned(function);
                }
                _ => {}
            }
            if !matches!(stmt, Stmt::ClassDef(_) | Stmt::FunctionDef(_)) {
                for block in crate::chained_assignment::blocks_of(stmt) {
                    self.statements(block, variable);
                }
            }
        }
    }

    /// Give the slot that `declared` declares its type.
    fn declaration(
        &self,
        declared: &mut StmtAnnAssign,
        variable: &dyn Fn(&Self, &str) -> Option<Made>,
    ) {
        let made = match declared.target.as_ref() {
            Expr::Name(name) => variable(self, name.id.as_str()),
            Expr::Attribute(attribute) => self
                .attributes
                .get(attribute.attr.as_str())
                .and_then(|values| self.common(values)),
            _ => None,
        };
        if let Some(retyped) = made.and_then(|class| retyped(&declared.annotation, &class)) {
            *declared.annotation = retyped;
        }
    }

    /// Give `function` the return type of what its `return`s all give back.
    fn returned(&mut self, function: &mut StmtFunctionDef) {
        let Some(annotation) = function.returns.as_deref() else {
            return;
        };
        if !function.decorator_list.is_empty()
            || function
                .parameters
                .iter()
                .any(|param| param.name().as_str() == "self")
        {
            return;
        }
        let stores = Stores::of(&function.body, Some(function));
        let values = stores.returned.iter().map(|value| match value {
            Some(Expr::Name(name)) => stores
                .names
                .get(name.id.as_str())
                .and_then(|given| self.common(given)),
            Some(other) => self.made(other),
            None => None,
        });
        let Some(all) = values.collect::<Option<Vec<_>>>() else {
            return;
        };
        let Some(first) = all
            .first()
            .filter(|first| all.iter().all(|made| made.class == first.class))
        else {
            return;
        };
        if let Some(retyped) = retyped(annotation, first) {
            self.functions
                .insert(function.name.to_string(), (first.clone(), retyped.clone()));
            function.returns = Some(Box::new(retyped));
        }
    }

    /// Declare the variables of the module that hold what a function whose return
    /// type changed gives: the type checker only knows what the function declared.
    fn module_variables(&self, body: &mut [Stmt]) {
        let stores = Stores::of(body, None);
        for stmt in body {
            let declared = match stmt {
                Stmt::Assign(assign) => match (assign.targets.as_slice(), assign.value.as_ref()) {
                    ([target @ Expr::Name(name)], Expr::Call(call))
                        if stores
                            .names
                            .get(name.id.as_str())
                            .is_some_and(|values| values.len() == 1) =>
                    {
                        let ty = call
                            .func
                            .as_name_expr()
                            .and_then(|called| self.functions.get(called.id.as_str()))
                            .map(|(_, ty)| ty.clone());
                        ty.map(|annotation| StmtAnnAssign {
                            node_index: AtomicNodeIndex::default(),
                            range: assign.range,
                            target: Box::new(target.clone()),
                            annotation: Box::new(annotation),
                            value: Some(assign.value.clone()),
                            simple: true,
                        })
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(annotated) = declared {
                *stmt = Stmt::AnnAssign(annotated);
            }
        }
    }
}

/// The type `annotation`, a `dict[K, V]`, with the class of `made` in the place of
/// `dict`. A `Counter` counts, so it names its keys alone.
fn retyped(annotation: &Expr, made: &Made) -> Option<Expr> {
    let Expr::Subscript(declared) = annotation else {
        return None;
    };
    let name = declared.value.as_name_expr()?.id.as_str();
    let Expr::Tuple(entry) = declared.slice.as_ref() else {
        return None;
    };
    let [key, value] = entry.elts.as_slice() else {
        return None;
    };
    if !matches!(name, "dict" | "Dict") {
        return None;
    }
    let slice = if made.class == "Counter" {
        if value.as_name_expr()?.id.as_str() != "int" {
            return None;
        }
        key.clone()
    } else {
        declared.slice.as_ref().clone()
    };
    let mut class = made.written.clone();
    ruff_python_ast::relocate::relocate_expr(&mut class, declared.value.range());
    Some(Expr::Subscript(ExprSubscript {
        node_index: AtomicNodeIndex::default(),
        range: declared.range,
        value: Box::new(class),
        slice: Box::new(slice),
        ctx: ExprContext::Load,
    }))
}

/// The values stored in the names and attributes of some statements, and those they
/// return. The scopes in them count for the names and attributes: a function in
/// them may store in both.
#[derive(Default)]
struct Stores {
    /// The values of each name, `None` where a store gives it no one value.
    names: HashMap<String, Vec<Option<Expr>>>,
    /// The same for each attribute.
    attributes: HashMap<String, Vec<Option<Expr>>>,
    /// The value of each `return` of the statements themselves.
    returned: Vec<Option<Expr>>,
    /// How many functions are around the statement.
    depth: usize,
}

impl Stores {
    /// What `body`, the statements of the module, a class or `function`, stores. A
    /// call stores in each parameter a value that nothing here says.
    fn of(body: &[Stmt], function: Option<&StmtFunctionDef>) -> Self {
        let mut stores = Self::default();
        for param in function.into_iter().flat_map(|own| own.parameters.iter()) {
            stores.unknown(param.name().as_str());
        }
        for stmt in body {
            stores.visit_stmt(stmt);
        }
        stores
    }

    /// Record that `name` may hold a value from outside the statements.
    fn unknown(&mut self, name: &str) {
        self.names.entry(name.to_owned()).or_default().push(None);
    }

    /// Record that `target` is given `value`.
    fn store(&mut self, target: &Expr, value: Option<&Expr>) {
        match target {
            Expr::Name(name) => self
                .names
                .entry(name.id.to_string())
                .or_default()
                .push(value.cloned()),
            Expr::Attribute(attribute) => self
                .attributes
                .entry(attribute.attr.to_string())
                .or_default()
                .push(value.cloned()),
            _ => {}
        }
    }
}

impl<'ast> Visitor<'ast> for Stores {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::Assign(assign)
                if matches!(
                    assign.targets.as_slice(),
                    [Expr::Name(_) | Expr::Attribute(_)]
                ) =>
            {
                for target in &assign.targets {
                    self.store(target, Some(&assign.value));
                }
                self.visit_expr(&assign.value);
            }
            Stmt::AnnAssign(declared) => {
                if let Some(value) = declared.value.as_deref() {
                    self.store(&declared.target, Some(value));
                    self.visit_expr(value);
                }
            }
            // The variable is of another scope, which stores in it too.
            Stmt::Global(StmtGlobal { names, .. }) | Stmt::Nonlocal(StmtNonlocal { names, .. })
                if self.depth == 0 =>
            {
                for name in names {
                    self.unknown(name.as_str());
                }
            }
            // `counts |= other` changes the object the name has.
            Stmt::AugAssign(aug) => self.visit_expr(&aug.value),
            Stmt::Return(returned) if self.depth == 0 => {
                self.returned.push(returned.value.as_deref().cloned());
                walk_stmt(self, stmt);
            }
            Stmt::FunctionDef(function) => {
                self.unknown(function.name.as_str());
                self.depth = self.depth.saturating_add(1);
                walk_stmt(self, stmt);
                self.depth = self.depth.saturating_sub(1);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        // Every other place that a value is stored in: a loop's variable, a part of
        // an unpacking, `with ... as`, `:=`.
        let context = match expr {
            Expr::Name(name) => name.ctx,
            Expr::Attribute(attribute) => attribute.ctx,
            _ => ExprContext::Load,
        };
        if context != ExprContext::Load {
            self.store(expr, None);
        }
        walk_expr(self, expr);
    }
}
