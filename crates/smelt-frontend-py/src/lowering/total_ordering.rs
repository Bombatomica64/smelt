// `@functools.total_ordering`: the orders a class does not write, from the one it
// does. `@dataclass(order=True)`: those of the tuple of its fields.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// They are the methods the decorators make in CPython (`functools._convert`,
// `dataclasses._order_fn`), written into the class.

/// Each order the decorator starts from, in the order it prefers them, with what
/// it makes of its answer `held` for each other one.
const ORDERS_MADE: [(&str, [(&str, &str); 3]); 4] = [
    ("__lt__", [("__gt__", "not held and self != other"), ("__le__", "held or self == other"), ("__ge__", "not held")]),
    ("__le__", [("__ge__", "not held or self == other"), ("__lt__", "held and self != other"), ("__gt__", "not held")]),
    ("__gt__", [("__lt__", "not held and self != other"), ("__ge__", "held or self == other"), ("__le__", "not held")]),
    ("__ge__", [("__le__", "not held or self == other"), ("__gt__", "held and self != other"), ("__lt__", "not held")]),
];

/// Add to `class` the orders `@total_ordering` gives it. None when it has no
/// such decorator, or writes no order.
fn write_total_order(class: &mut StmtClassDef) {
    if !is_decorated_with(&class.decorator_list, "total_ordering") {
        return;
    }
    let written = |name: &str| {
        class.body.iter().rev().find_map(|stmt| match stmt {
            Stmt::FunctionDef(function) if function.name.as_str() == name => Some(function.clone()),
            _ => None,
        })
    };
    let Some((root, (own, made))) = ORDERS_MADE.iter().find_map(|order| Some((written(order.0)?, order))) else {
        return;
    };
    // One that never answers `NotImplemented` has nothing to pass on.
    let declines = DeclineFinder::of(&root.body);
    let passed = if declines.is_returned { "    if held is NotImplemented:\n        return NotImplemented\n" } else { "" };
    let operand = root.parameters.iter().nth(1).and_then(ruff_python_ast::AnyParameterRef::annotation);
    let mut added = Vec::new();
    for (name, answer) in made.iter().filter(|(name, _)| written(name).is_none()) {
        let source = format!("def {name}(self, other) -> bool:\n    held = self.{own}(other)\n{passed}    return {answer}\n");
        added.extend(order_method(&source, operand.cloned(), class.name.range));
    }
    class.body.extend(added);
}

/// The method `source` spells, whose last parameter is an `operand`, at `range`.
fn order_method(source: &str, operand: Option<Expr>, range: TextRange) -> Option<Stmt> {
    let mut stmt = ruff_python_parser::parse_module(source).ok()?.into_syntax().body.into_iter().next()?;
    ModuleBuilder::relocate_synthesized(&mut stmt, range);
    let mut function = stmt.function_def_stmt()?;
    function.range = range;
    function.parameters.args.last_mut()?.parameter.annotation = operand.map(Box::new);
    Some(Stmt::FunctionDef(function))
}

/// What the `@dataclass` of each class of some modules reads of it, by the name
/// of the class.
#[derive(Debug, Default, Clone)]
struct DataclassFields(HashMap<String, DeclaredFields>);

/// The bases of a class, and each field it declares with whether an order
/// compares it.
#[derive(Debug, Clone)]
struct DeclaredFields {
    /// The bases, by their last names.
    bases: Vec<String>,
    /// The fields; none in a class that is no dataclass.
    fields: Vec<(String, bool)>,
    /// Whether `@dataclass` gives it orders.
    is_ordered: bool,
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for DataclassFields {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        if let Stmt::ClassDef(class) = stmt {
            let bases = class.bases().iter().filter_map(|base| last_name(base.as_subscript_expr().map_or(base, |generic| &generic.value)).map(str::to_owned)).collect();
            let is_dataclass = is_decorated_with(&class.decorator_list, "dataclass");
            let fields = class.body.iter().filter(|_| is_dataclass).filter_map(Self::field).collect();
            self.0.insert(class.name.to_string(), DeclaredFields { bases, fields, is_ordered: generates_orders(class) });
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }
}

impl DataclassFields {
    /// The field `stmt` declares.
    fn field(stmt: &Stmt) -> Option<(String, bool)> {
        let declared = stmt.as_ann_assign_stmt()?;
        let annotation = declared.annotation.as_subscript_expr().map_or(declared.annotation.as_ref(), |given| &given.value);
        if matches!(last_name(annotation), Some("ClassVar" | "InitVar" | "KW_ONLY")) {
            return None;
        }
        let is_left_out = matches!(declared.value.as_deref(), Some(Expr::Call(call)) if last_name(&call.func) == Some("field") && is_keyword_false(call, "compare"));
        Some((expr_simple_name(&declared.target)?.to_owned(), !is_left_out))
    }

    /// The fields an order of the dataclass `class` compares, those of the
    /// classes above it first.
    fn compared(&self, class: &str) -> Vec<String> {
        let mut found = indexmap::IndexMap::new();
        self.gather(class, &mut found);
        found.into_iter().filter_map(|(name, is_compared)| is_compared.then_some(name)).collect()
    }

    /// The topmost class above `class` that `@dataclass` gives orders: Python may
    /// ask an instance of each to compare itself to one of any other.
    fn ordered_above<'a>(&'a self, class: &str) -> Option<&'a str> {
        let above = self.0.get(class)?.bases.iter().filter(|base| *base != class);
        above.into_iter().find_map(|base| self.ordered_above(base).or_else(|| self.0.get(base)?.is_ordered.then_some(base.as_str())))
    }

    /// Add the fields of `class` to `found`: one declared again keeps its place.
    fn gather(&self, class: &str, found: &mut indexmap::IndexMap<String, bool>) {
        let Some(declared) = self.0.get(class) else {
            return;
        };
        for base in declared.bases.iter().rev().filter(|base| *base != class) {
            self.gather(base, found);
        }
        found.extend(declared.fields.iter().cloned());
    }
}

/// Whether `@dataclass(order=True)` makes the orders of `class`.
fn generates_orders(class: &StmtClassDef) -> bool {
    class.decorator_list.iter().any(|decorator| {
        matches!(&decorator.expression, Expr::Call(call) if last_name(&call.func) == Some("dataclass")
            && call.arguments.find_keyword("order").is_some_and(|keyword| matches!(&keyword.value, Expr::BooleanLiteral(literal) if literal.value)))
    })
}

/// Add to `class` the orders `@dataclass(order=True)` gives it: those of the
/// tuples of its fields, for two instances of one class.
fn write_dataclass_orders(class: &mut StmtClassDef, fields: &DataclassFields) {
    if !generates_orders(class) {
        return;
    }
    let compared = fields.compared(class.name.as_str());
    let tuple_of = |instance: &str| format!("({})", compared.iter().map(|name| format!("{instance}.{name},")).collect::<String>());
    let (own, others) = (tuple_of("self"), tuple_of("other"));
    let mut operand = name_expr(class.name.as_str(), class.name.range);
    let generic = class.bases().iter().filter_map(Expr::as_subscript_expr).find(|base| last_name(&base.value) == Some("Generic")).map(|base| Expr::clone(&base.slice));
    let declared = class.type_params.as_ref().and_then(|params| synthesized_expression(&params.iter().map(|param| format!("{},", param.name())).collect::<String>(), class.name.range));
    if let Some(arguments) = generic.or(declared) {
        operand = Expr::Subscript(ruff_python_ast::ExprSubscript {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: class.name.range,
            value: Box::new(operand),
            slice: Box::new(arguments),
            ctx: ruff_python_ast::ExprContext::Load,
        });
    }
    let mut test = "type(other) is not type(self)".to_owned();
    if let Some(top) = fields.ordered_above(class.name.as_str()) {
        let written = class.bases().iter().find(|base| base.as_subscript_expr().and_then(|generic| last_name(&generic.value)) == Some(top));
        operand = written.cloned().unwrap_or_else(|| name_expr(top, class.name.range));
        test = format!("not isinstance(other, {}) or {test}", class.name);
    }
    let orders = [("__lt__", "<"), ("__le__", "<="), ("__gt__", ">"), ("__ge__", ">=")];
    let made = orders.iter().filter_map(|(name, op)| {
        let source = format!("def {name}(self, other) -> bool:\n    if {test}:\n        return NotImplemented\n    return {own} {op} {others}\n");
        order_method(&source, Some(operand.clone()), class.name.range)
    });
    let added = made.collect::<Vec<_>>();
    class.body.extend(added);
}
