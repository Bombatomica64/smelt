//! What a module asks of the values it has no type for: which attributes, so that the
//! classes answer them, and whether it calls one, so that the functions say how they
//! bind their arguments.

use ruff_python_ast::Expr;
use ruff_text_size::Ranged;
use ty_python_semantic::HasType;
use ty_python_semantic::types::Type;

use crate::{TypeCollector, slots};

/// Whether `spelling` is a `Callable[..., R]`.
fn is_open_callable(spelling: &str) -> bool {
    spelling.trim_start_matches('(').starts_with("...)")
}

impl TypeCollector<'_, '_> {
    /// Whether `ty` knows nothing of what `expr` is.
    fn is_unknown(&self, expr: &Expr) -> bool {
        expr.inferred_type(self.model)
            .is_none_or(|ty| matches!(ty, Type::Dynamic(_) | Type::Divergent(_)))
    }

    /// Whether `ty` knows nothing of what `expr` is, or of one of the values it may be.
    fn has_no_type(&self, expr: &Expr) -> bool {
        let spelled = self.reader.spelling(expr);
        self.is_unknown(expr)
            || spelled.is_some_and(|spelling| {
                let mut parts = spelling.split([' ', '|', '&', '(', ')']);
                parts.any(|part| matches!(part, "Any" | "object" | "<Protocol"))
            })
    }

    /// Whether `called` may be a value of no static type, or a function whose parameters
    /// its type does not say.
    fn is_untyped_function(&self, called: &Expr) -> bool {
        // The class of the value has the method.
        if let Expr::Attribute(method) = called
            && self.has_no_type(&method.value)
        {
            return false;
        }
        let spelled = self.reader.spelling(called);
        self.is_unknown(called)
            || spelled.is_some_and(|spelling| {
                slots::union_members(&spelling).into_iter().any(|member| {
                    matches!(member, "Any" | "object" | "Unknown") || is_open_callable(member)
                })
            })
    }

    /// Record what `expr` answers where it calls a function whose type does not say what
    /// it takes.
    pub(super) fn record_open_answer(&mut self, expr: &Expr) {
        let Expr::Call(call) = expr else {
            return;
        };
        let called = self.reader.spelling(&call.func);
        let is_open = called.is_some_and(|spelling| {
            slots::union_members(&spelling)
                .into_iter()
                .any(is_open_callable)
        });
        if is_open && let Some(answer) = self.reader.spelling(expr) {
            self.resolved.open_answers.insert(call.range(), answer);
        }
    }

    /// Record the attribute that `expr` names where its value has no type of its own,
    /// or by a text (`getattr(value, "name")`).
    pub(super) fn record_untyped_attribute(&mut self, expr: &Expr) {
        let name = match expr {
            // A method that is called is no value.
            Expr::Attribute(attribute) if self.called.contains(&attribute.range()) => None,
            Expr::Attribute(attribute) => self
                .has_no_type(&attribute.value)
                .then(|| attribute.attr.to_string()),
            Expr::Call(call) => match (call.func.as_ref(), call.arguments.args.as_ref()) {
                (Expr::Name(called), [_, Expr::StringLiteral(name), ..])
                    if matches!(called.id.as_str(), "getattr" | "hasattr" | "setattr") =>
                {
                    Some(name.value.to_str().to_owned())
                }
                // Only the function knows what it does with the arguments.
                _ => self
                    .is_untyped_function(&call.func)
                    .then(|| "()".to_owned()),
            },
            _ => None,
        };
        self.resolved.untyped_attributes.extend(name);
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result, ensure};
    use ruff_text_size::{TextRange, TextSize};

    use crate::resolve_module_types;

    /// Check that `source` asks values without a type for `names` and nothing else.
    fn asks(source: &str, names: &[&str]) -> Result<()> {
        let types = resolve_module_types(
            &format!("from collections.abc import Callable\nfrom typing import Any\n{source}"),
            "m",
        )?;
        let asked: Vec<&str> = types
            .untyped_attributes()
            .iter()
            .map(String::as_str)
            .collect();
        ensure!(asked == names, "{source}: {asked:?} for {names:?}");
        Ok(())
    }

    /// An attribute is asked where its value has no type, and a method that is called is
    /// no attribute. A text that names one asks any value for it.
    #[test]
    fn attributes_of_values_without_a_type() -> Result<()> {
        asks(
            "def f(a: Any) -> None:\n    a.n = a.m\n    a.go()\n",
            &["m", "n"],
        )?;
        asks(
            "class P:\n    n = 1\ndef f(p: P, s: str) -> None:\n    p.n\n    s.upper()\n",
            &[],
        )?;
        asks(
            "def f(p: str) -> object:\n    return getattr(p, 'n', 0)\n",
            &["n"],
        )
    }

    /// A call of a value whose type does not say what it takes, by itself or in a union,
    /// asks the functions how they bind; one of a function that answers an `Any` does not.
    #[test]
    fn calls_of_values_without_a_type() -> Result<()> {
        asks("def f(a: Any) -> None:\n    a(1)\n", &["()"])?;
        asks(
            "def f(a: Callable[..., int] | None) -> None:\n    if a:\n        a(1)\n",
            &["()"],
        )?;
        asks(
            "def g(a: Any) -> Any:\n    return a\ndef f(b: Callable[[int], Any]) -> None:\n    g(1)\n    b(2)\n",
            &[],
        )
    }

    /// What a `Callable[..., R]` answers is known where it is called.
    #[test]
    fn answers_of_open_callables() -> Result<()> {
        let source = "from collections.abc import Callable\ndef f(a: Callable[..., int], b: Callable[[], int]) -> int:\n    return a(1) + b()\n";
        let types = resolve_module_types(source, "m")?;
        let answer = |call: &str| {
            let start = source.find(call).context("the call")?;
            let range = TextRange::at(TextSize::try_from(start)?, TextSize::of(call));
            anyhow::Ok(types.open_answer_at(range).map(str::to_owned))
        };
        ensure!(
            answer("a(1)")?.as_deref() == Some("int"),
            "the answer of the open one"
        );
        ensure!(answer("b()")?.is_none(), "the other has its own type");
        Ok(())
    }
}
