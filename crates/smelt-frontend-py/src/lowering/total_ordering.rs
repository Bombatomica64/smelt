// `@functools.total_ordering`: the orders a class does not write, from the one it
// does.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// They are the methods the decorator makes in CPython (`functools._convert`),
// written into the class.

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
        let Some(mut stmt) = ruff_python_parser::parse_module(&source).ok().and_then(|parsed| parsed.into_syntax().body.into_iter().next()) else {
            continue;
        };
        ModuleBuilder::relocate_synthesized(&mut stmt, class.name.range);
        let Stmt::FunctionDef(mut function) = stmt else {
            continue;
        };
        function.range = class.name.range;
        if let Some(other) = function.parameters.args.last_mut() {
            other.parameter.annotation = operand.map(|annotation| Box::new(annotation.clone()));
        }
        added.push(Stmt::FunctionDef(function));
    }
    class.body.extend(added);
}
