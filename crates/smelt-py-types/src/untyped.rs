//! What a module asks of the values it has no type for: which attributes, so that the
//! classes answer them, and whether it calls one, so that the functions say how they
//! bind their arguments.

use ruff_python_ast::{CmpOp, Expr, Pattern, Stmt};
use ruff_text_size::Ranged;

use crate::{TypeCollector, slots};

/// Whether `spelling` is a `Callable[..., R]`.
fn is_open_callable(spelling: &str) -> bool {
    spelling.trim_start_matches('(').starts_with("...)")
}

/// Whether `spelling` is a type that says nothing of the value.
fn says_nothing(spelling: &str) -> bool {
    matches!(spelling, "Any" | "object" | "Unknown")
}

/// Whether `spelling` is a generic class at type arguments nobody knows: what a test
/// finds a value of no type to be (`isinstance(x, Box)`).
fn has_unknown_arguments(spelling: &str) -> bool {
    generic_class(spelling).is_some_and(|(_, arguments)| {
        arguments
            .iter()
            .all(|argument| argument.contains("Unknown"))
    })
}

/// A generic class and its type arguments, as they are spelled.
type GenericSpelling<'a> = (&'a str, Vec<String>);

/// The class and the type arguments of `Box[int]`; an argument that is a literal is of
/// the type of the literal.
fn generic_class(spelling: &str) -> Option<GenericSpelling<'_>> {
    let (class, inside) = spelling.strip_suffix(']')?.split_once('[')?;
    let arguments = slots::top_level_parts(inside, ',')
        .into_iter()
        .map(str::trim);
    let widened = arguments
        .map(|argument| crate::widen_literal(argument).unwrap_or_else(|| argument.to_owned()));
    Some((class, widened.collect()))
}

/// The last name of `expr`: that of a class in a module too.
fn last_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name(name) => Some(name.id.as_str()),
        Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
        _ => None,
    }
}

impl TypeCollector<'_, '_> {
    /// Whether the type of `expr`, or of one of the values it may be, is one `is_open`
    /// says yes to, or none that `ty` knows.
    fn may_be(&self, expr: &Expr, is_open: impl Fn(&str) -> bool) -> bool {
        self.reader.whole_spelling(expr).is_none_or(|spelling| {
            let members = slots::union_members(&spelling).into_iter();
            let mut parts = members.flat_map(|member| member.split(" & "));
            parts.any(|part| says_nothing(part) || is_open(part))
        })
    }

    /// Whether `ty` knows nothing of what `expr` is, or of one of the values it may be.
    fn has_no_type(&self, expr: &Expr) -> bool {
        self.may_be(expr, |part| part.starts_with("<Protocol"))
    }

    /// Whether `called` may be a value of no static type, or a function whose parameters
    /// its type does not say.
    fn is_untyped_function(&self, called: &Expr) -> bool {
        // The class of the value has the method.
        let is_method =
            matches!(called, Expr::Attribute(method) if self.has_no_type(&method.value));
        !is_method && self.may_be(called, is_open_callable)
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
            Expr::Attribute(attribute) => {
                let name = attribute.attr.to_string();
                let is_generic = self.may_be(&attribute.value, has_unknown_arguments);
                if is_generic && !self.is_in_equality {
                    self.resolved.generic_attributes.insert(name.clone());
                }
                let is_asked =
                    self.has_no_type(&attribute.value) || (is_generic && self.is_in_equality);
                is_asked.then_some(name)
            }
            Expr::Call(call) => match (call.func.as_ref(), call.arguments.args.as_ref()) {
                (Expr::Name(called), [_, Expr::StringLiteral(name), ..])
                    if matches!(called.id.as_str(), "getattr" | "hasattr" | "setattr") =>
                {
                    Some(name.value.to_str().to_owned())
                }
                (Expr::Name(called), [tested, classes]) if called.id.as_str() == "isinstance" => {
                    if !self.is_in_equality && self.has_no_type(tested) {
                        self.record_found_classes(classes);
                    }
                    None
                }
                // Only the function knows what it does with the arguments.
                _ => self
                    .is_untyped_function(&call.func)
                    .then(|| "()".to_owned()),
            },
            _ => None,
        };
        let asked = if self.is_in_equality {
            &mut self.resolved.compared_attributes
        } else {
            &mut self.resolved.untyped_attributes
        };
        asked.extend(name);
    }

    /// Record `classes`, which a test may find a value of no type to be an instance of: a
    /// class, a tuple of them or a union.
    fn record_found_classes(&mut self, classes: &Expr) {
        match classes {
            Expr::Tuple(several) => {
                for class in &several.elts {
                    self.record_found_classes(class);
                }
            }
            Expr::BinOp(either) => {
                self.record_found_classes(&either.left);
                self.record_found_classes(&either.right);
            }
            class => {
                let name = last_name(class).map(ToOwned::to_owned);
                self.resolved.found_classes.extend(name);
            }
        }
    }

    /// Record the classes that the patterns of `stmt`, a `match`, read attributes of where
    /// the value may have no type of its own.
    pub(super) fn record_matched_classes(&mut self, stmt: &Stmt) {
        let Stmt::Match(matched) = stmt else {
            return;
        };
        let is_open = self.has_no_type(&matched.subject);
        for case in &matched.cases {
            self.record_class_pattern(&case.pattern, is_open);
        }
    }

    /// Record the classes of `pattern`; `is_open` says that its value may have no type. What
    /// is inside a value is taken to have none.
    fn record_class_pattern(&mut self, pattern: &Pattern, is_open: bool) {
        match pattern {
            Pattern::MatchClass(class) => {
                if is_open && let Some(name) = last_name(&class.cls) {
                    self.resolved.found_classes.insert(name.to_owned());
                    if !class.arguments.patterns.is_empty() {
                        self.resolved.matched_classes.insert(name.to_owned());
                    }
                    let keywords = class.arguments.keywords.iter();
                    let attributes = keywords.map(|keyword| keyword.attr.to_string());
                    self.resolved.generic_attributes.extend(attributes);
                }
                let named = class.arguments.keywords.iter().map(|named| &named.pattern);
                for inner in class.arguments.patterns.iter().chain(named) {
                    self.record_class_pattern(inner, true);
                }
            }
            Pattern::MatchSequence(sequence) => {
                for item in &sequence.patterns {
                    self.record_class_pattern(item, true);
                }
            }
            Pattern::MatchMapping(mapping) => {
                for value in &mapping.patterns {
                    self.record_class_pattern(value, true);
                }
            }
            Pattern::MatchAs(named) => {
                if let Some(inner) = &named.pattern {
                    self.record_class_pattern(inner, is_open);
                }
            }
            Pattern::MatchOr(either) => {
                for way in &either.patterns {
                    self.record_class_pattern(way, is_open);
                }
            }
            Pattern::MatchValue(_) | Pattern::MatchSingleton(_) | Pattern::MatchStar(_) => {}
        }
    }

    /// Record what `expr`, an `==` or a `!=`, compares at type arguments that differ.
    pub(super) fn record_comparison(&mut self, expr: &Expr) {
        let Expr::Compare(compare) = expr else {
            return;
        };
        for (op, sides) in compare.ops.iter().zip(compare.operands.windows(2)) {
            if matches!(op, CmpOp::Eq | CmpOp::NotEq)
                && let [left, right] = sides
            {
                self.record_compared(left, right);
            }
        }
    }

    /// Record the generic classes that `left` and `right` may both be instances of, at
    /// type arguments that differ.
    fn record_compared(&mut self, left: &Expr, right: &Expr) {
        let spellings =
            [left, right].map(|side| self.reader.whole_spelling(side).unwrap_or_default());
        let [left_members, right_members] =
            spellings.each_ref().map(|side| slots::union_members(side));
        let is_open = |members: &[&str]| members.iter().any(|member| says_nothing(member));
        let (left_open, right_open) = (is_open(&left_members), is_open(&right_members));
        let apart = &mut self.resolved.compared_apart;
        if left_open && right_open {
            apart.insert("object".to_owned());
        }
        let left_classes: Vec<_> = left_members.into_iter().filter_map(generic_class).collect();
        let right_classes: Vec<_> = right_members
            .into_iter()
            .filter_map(generic_class)
            .collect();
        for (class, arguments) in &left_classes {
            let is_apart =
                |(other, given): &GenericSpelling<'_>| other == class && given != arguments;
            if right_open || right_classes.iter().any(is_apart) {
                apart.insert((*class).to_owned());
            }
        }
        if left_open {
            apart.extend(right_classes.iter().map(|(class, _)| (*class).to_owned()));
        }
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

    /// A generic class that a test or a pattern finds in an `object` is asked for the
    /// attributes read of it at type arguments nobody knows; one in a slot of a type, or
    /// the operand of its own `__eq__`, is not.
    #[test]
    fn attributes_of_generic_classes_in_objects() -> Result<()> {
        let asks_box = |code: &str| -> Result<bool> {
            let source = format!("class Box[T]:\n    n: T\n{code}");
            Ok(resolve_module_types(&source, "m")?.asks_generic("Box", "n"))
        };
        let test = "    if isinstance(a, Box):\n        a.n\n";
        let pattern = "    match a:\n        case Box(n=1):\n            pass\n";
        for code in [test, pattern] {
            ensure!(asks_box(&format!("def f(a: object) -> None:\n{code}"))?);
            ensure!(!asks_box(&format!("def f(a: Box[int]) -> None:\n{code}"))?);
        }
        ensure!(!asks_box(
            "    def __eq__(self, o: object) -> bool:\n        return isinstance(o, Box) and self.n == o.n\n"
        )?);
        Ok(())
    }

    /// Instances are compared apart where their type arguments differ, or one has no type.
    #[test]
    fn classes_compared_at_other_type_arguments() -> Result<()> {
        let apart = |compared: &str| -> Result<bool> {
            let source = format!(
                "class Box[T]:\n    pass\ndef f(a: Box[int], b: Box[str] | str, c: object) -> None:\n    {compared}\n"
            );
            Ok(resolve_module_types(&source, "m")?.compares_apart("Box"))
        };
        ensure!(apart("a == b")? && apart("c != a")? && apart("c == c")?);
        ensure!(
            !apart("a == a")?
                && !apart("a == Box[int]()")?
                && !apart("a is b")?
                && !apart("c == 1")?
        );
        Ok(())
    }

    /// A call of a value whose type does not say what it takes, by itself or in a union,
    /// asks the functions how they bind; one of a function that answers an `Any` does not.
    #[test]
    fn calls_of_values_without_a_type() -> Result<()> {
        asks("def f(a: Any) -> None:\n    a(1)\n", &["()"])?;
        asks(
            "def f(a: Any, b: Any | None) -> None:\n    if a:\n        a.go()\n    if b:\n        b.go()\n",
            &[],
        )?;
        asks(
            "def f(a: Any | None) -> None:\n    if a:\n        a(1)\n    a.n\n",
            &["()", "n"],
        )?;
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
