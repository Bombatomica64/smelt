//! `Shape = Square`: a second name for a class, read as the class it is.
//!
//! ```python
//! Key = Point
//! def add(seen: set[Key]) -> None:
//!     seen.add(Key(0))      # seen: set[Point]; seen.add(Point(0))
//! ```
//!
//! A person porting it writes the class, or `type Key = Point;`. So before anything
//! reads the module each use of the name becomes the class's own, in annotations,
//! calls and tests alike, and the assignment says that it is a `TypeAlias`, which is
//! what an importer of the module and a quoted annotation ask.
//!
//! That holds of a name the module binds once, to a class it declares itself or to a
//! builtin one that it does not bind. A scope that binds either name again has its own.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root and the lowering read this private module"
)]

use std::collections::{HashMap, HashSet};

use ruff_python_ast::visitor::transformer::{self, Transformer};
use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{
    AtomicNodeIndex, Comprehension, Expr, ExprContext, ExprDictComp, ExprGenerator, ExprListComp,
    ExprName, ExprSetComp, Stmt, StmtAnnAssign, Suite, name::Name,
};
use ruff_text_size::Ranged as _;

use crate::distinct_classes::Scope;

/// Whether Python's `builtins` has a class `name`.
fn is_builtin_class(name: &str) -> bool {
    const TYPES: [&str; 12] = [
        "int",
        "float",
        "str",
        "bool",
        "bytes",
        "object",
        "list",
        "dict",
        "set",
        "frozenset",
        "tuple",
        "range",
    ];
    TYPES.contains(&name) || smelt_stdlib::py_exceptions::builtin_exception_chain(name).is_some()
}

/// The name and the class of `Key = Point` or `Key: TypeAlias = Point`.
fn second_name(stmt: &Stmt) -> Option<(&ExprName, &ExprName)> {
    let (target, value) = match stmt {
        Stmt::Assign(assign) => match assign.targets.as_slice() {
            [target] => (target, assign.value.as_ref()),
            _ => return None,
        },
        Stmt::AnnAssign(assign) if is_alias_marker(&assign.annotation) => {
            (assign.target.as_ref(), assign.value.as_deref()?)
        }
        _ => return None,
    };
    target.as_name_expr().zip(value.as_name_expr())
}

/// Whether `annotation` is `TypeAlias`.
fn is_alias_marker(annotation: &Expr) -> bool {
    match annotation {
        Expr::Name(name) => name.id == "TypeAlias",
        Expr::Attribute(attribute) => &attribute.attr == "TypeAlias",
        _ => false,
    }
}

/// The names that some function of a module binds for the module.
#[derive(Default)]
struct Globals(HashSet<Name>);

impl<'a> Visitor<'a> for Globals {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if let Stmt::Global(global) = stmt {
            self.0
                .extend(global.names.iter().map(|name| name.id.clone()));
        }
        visitor::walk_stmt(self, stmt);
    }
}

/// Writes the class for each use of a second name.
struct AsClass(HashMap<Name, Name>);

impl AsClass {
    /// The same in a scope that binds `bound`; `None` where that changes nothing.
    fn inside(&self, bound: &Scope) -> Option<Self> {
        let is_bound = |name: &Name| bound.times_bound(name) > 0;
        let is_own = |(name, class): &(&Name, &Name)| !is_bound(name) && !is_bound(class);
        let kept = self.0.iter().filter(is_own);
        let kept: HashMap<Name, Name> = kept
            .map(|(name, class)| (name.clone(), class.clone()))
            .collect();
        (kept.len() < self.0.len()).then_some(Self(kept))
    }
}

/// What a comprehension over `walks` walks first, which is read outside of it. Its own
/// names go to `bound`.
fn walked_outside<'e>(walks: &'e mut [Comprehension], bound: &mut Scope) -> Option<&'e mut Expr> {
    bound.bind_targets(walks);
    walks.first_mut().map(|walk| &mut walk.iter)
}

impl Transformer for AsClass {
    fn visit_stmt(&self, stmt: &mut Stmt) {
        let scope = match stmt {
            Stmt::FunctionDef(function) => {
                let mut bound = Scope::of_body(&function.body);
                bound.bind_parameters(&function.parameters);
                if let Some(params) = &function.type_params {
                    bound.bind_type_params(params);
                }
                self.inside(&bound)
            }
            Stmt::ClassDef(class) => self.inside(&Scope::of_body(&class.body)),
            _ => None,
        };
        let Some(inner) = scope else {
            return transformer::walk_stmt(self, stmt);
        };
        transformer::walk_stmt(&inner, stmt);
        // What the scope does not hold is outside it: the decorators, what a function
        // takes, the bases and the methods of a class.
        match stmt {
            Stmt::FunctionDef(function) => {
                let decorators = &mut function.decorator_list;
                decorators
                    .iter_mut()
                    .for_each(|decorator| self.visit_decorator(decorator));
                if function.type_params.is_none() {
                    self.visit_parameters(&mut function.parameters);
                    function
                        .returns
                        .iter_mut()
                        .for_each(|returned| self.visit_annotation(returned));
                }
            }
            Stmt::ClassDef(class) => {
                let decorators = &mut class.decorator_list;
                decorators
                    .iter_mut()
                    .for_each(|decorator| self.visit_decorator(decorator));
                class
                    .arguments
                    .iter_mut()
                    .for_each(|bases| self.visit_arguments(bases));
                let methods = class
                    .body
                    .iter_mut()
                    .filter(|member| member.is_function_def_stmt());
                methods.for_each(|method| self.visit_stmt(method));
            }
            _ => {}
        }
    }

    fn visit_expr(&self, expr: &mut Expr) {
        let mut bound = Scope::of_body(&[]);
        let first = match expr {
            Expr::Name(name) if name.ctx == ExprContext::Load => {
                if let Some(class) = self.0.get(&name.id) {
                    name.id = class.clone();
                }
                return;
            }
            Expr::Lambda(lambda) => {
                if let Some(parameters) = &lambda.parameters {
                    bound.bind_parameters(parameters);
                }
                None
            }
            Expr::ListComp(ExprListComp { generators, .. })
            | Expr::SetComp(ExprSetComp { generators, .. })
            | Expr::Generator(ExprGenerator { generators, .. }) => {
                walked_outside(generators, &mut bound)
            }
            Expr::DictComp(ExprDictComp { generators, .. }) => {
                walked_outside(generators, &mut bound)
            }
            _ => None,
        };
        if let Some(walked) = first {
            self.visit_expr(walked);
        }
        match self.inside(&bound) {
            Some(inner) => transformer::walk_expr(&inner, expr),
            None => transformer::walk_expr(self, expr),
        }
    }
}

/// Read each second name for a class in `body`, the statements of a module, as the class.
pub(crate) fn resolve(body: &mut Suite) {
    if !body.iter().any(|stmt| second_name(stmt).is_some()) {
        return;
    }
    let mut classes: HashMap<Name, Name> = HashMap::new();
    let bound = Scope::of_body(body);
    let mut globals = Globals::default();
    globals.visit_body(body);
    let is_bound_once = |name: &Name| bound.times_bound(name) == 1 && !globals.0.contains(name);
    let declared: HashSet<&str> = body
        .iter()
        .filter_map(|stmt| stmt.as_class_def_stmt())
        .map(|class| class.name.as_str())
        .collect();
    for (name, value) in body.iter().filter_map(second_name) {
        let is_class = is_bound_once(&value.id) && declared.contains(value.id.as_str())
            || bound.times_bound(&value.id) == 0
                && !globals.0.contains(&value.id)
                && is_builtin_class(&value.id);
        let class = classes
            .get(&value.id)
            .or_else(|| is_class.then_some(&value.id));
        if let Some(class) = class.filter(|_| is_bound_once(&name.id)).cloned() {
            classes.insert(name.id.clone(), class);
        }
    }
    if classes.is_empty() {
        return;
    }
    let named = AsClass(classes);
    named.visit_body(body);
    for stmt in body {
        if let Stmt::Assign(assign) = stmt
            && let [Expr::Name(target)] = assign.targets.as_slice()
            && named.0.contains_key(&target.id)
        {
            *stmt = Stmt::AnnAssign(StmtAnnAssign {
                node_index: AtomicNodeIndex::default(),
                range: assign.range,
                annotation: Box::new(Expr::Name(ExprName {
                    node_index: AtomicNodeIndex::default(),
                    range: target.range(),
                    id: Name::new_static("TypeAlias"),
                    ctx: ExprContext::Load,
                })),
                target: Box::new(Expr::Name(target.clone())),
                value: Some(assign.value.clone()),
                simple: true,
            });
        }
    }
}
