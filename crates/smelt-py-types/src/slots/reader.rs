//! What the expressions of a file are, and which place each one reads.

use std::collections::BTreeSet;

use ruff_db::files::File;
use ruff_python_ast::{AnyNodeRef, Expr};
use ruff_text_size::Ranged;
use ty_python_semantic::types::Type;
use ty_python_semantic::types::ide_support::call_signature_details;
use ty_python_semantic::{
    HasType, ImportAliasResolution, ProgramEnvironment, ResolvedDefinition, SemanticModel,
    definitions_for_attribute, definitions_for_name,
};

use super::spelling::{Collection, container_arguments, holds_abstract, union_members, value_step};
use super::{Flow, Node, Position, Source, distinct};
use crate::db::SmeltTyDb;

/// Says what the expressions of a file are.
#[derive(Clone, Copy)]
pub(crate) struct Reader<'a, 'db> {
    /// The database of `ty`.
    pub db: &'db SmeltTyDb,
    /// What a type is shown in.
    pub environment: &'a ProgramEnvironment<'db>,
    /// The types of the file.
    pub model: &'a SemanticModel<'db>,
    /// The files of the program.
    pub files: &'a [File],
    /// Which of them this one is.
    pub file: usize,
}

/// What `func`, called, names: `Box` in `Box[int](1)`.
pub(super) fn called_name(func: &Expr) -> &Expr {
    match func {
        Expr::Subscript(subscript) => &subscript.value,
        named => named,
    }
}

/// The class of `expr`, a new container without items, whose types it does not say.
pub(super) fn empty_container(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::List(list) if list.elts.is_empty() => Some("list"),
        Expr::Dict(dict) if dict.items.is_empty() => Some("dict"),
        Expr::Call(call) if call.arguments.is_empty() => match call.func.as_ref() {
            Expr::Name(name) => Some(name.id.as_str())
                .filter(|class| matches!(*class, "list" | "dict" | "set" | "tuple" | "frozenset")),
            _ => None,
        },
        _ => None,
    }
}

impl Reader<'_, '_> {
    /// `offset` in this file.
    pub(super) fn here(&self, ranged: &impl Ranged) -> Position {
        (self.file, ranged.start().to_u32())
    }

    /// Where the first of `definitions` that has an annotation is, or the first of
    /// all: the one place that every definition of a variable is.
    pub(super) fn place_of(
        &self,
        flow: &Flow,
        definitions: &[ResolvedDefinition<'_>],
    ) -> Option<Position> {
        let mut places = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let range = definition.focus_range(self.db);
            let file = self.files.iter().position(|file| *file == range.file())?;
            places.push((file, range.range().start().to_u32()));
        }
        places.sort_unstable();
        let is_annotated = |at: &&Position| {
            flow.places
                .get(&(**at, Vec::new()))
                .is_some_and(|place| place.is_annotated)
        };
        places
            .iter()
            .find(is_annotated)
            .or_else(|| places.first())
            .copied()
    }

    /// Where the variable, attribute or function that `expr` names is defined. `None`
    /// for one that is not the program's.
    pub(super) fn named_place(&self, flow: &Flow, expr: &Expr) -> Option<Position> {
        let definitions = match expr {
            Expr::Name(name) => definitions_for_name(
                self.model,
                name.id.as_str(),
                AnyNodeRef::from(name),
                ImportAliasResolution::ResolveAliases,
            ),
            Expr::Attribute(attribute) => definitions_for_attribute(self.model, attribute),
            _ => return None,
        };
        self.place_of(flow, &definitions)
    }

    /// The type of `expr` as `ty` shows it.
    pub(crate) fn spelling(&self, expr: &Expr) -> Option<String> {
        crate::displayable_type(self.db, self.environment, expr.inferred_type(self.model)?)
    }

    /// How `ty` displays the type of `expr`, one with an `Any` in it included.
    pub(crate) fn whole_spelling(&self, expr: &Expr) -> Option<String> {
        let ty = expr.inferred_type(self.model)?;
        Some(crate::whole_spelling(self.db, self.environment, ty))
    }

    /// Where a value of the abstract type that `expr` has comes from.
    pub(super) fn origin(&self, flow: &Flow, expr: &Expr) -> Option<Node> {
        let whole = |at: Position| (at, Vec::new());
        match expr {
            Expr::Name(_) | Expr::Attribute(_) => self.named_place(flow, expr).map(whole),
            Expr::Subscript(subscript) if subscript.slice.is_slice_expr() => {
                self.origin(flow, &subscript.value)
            }
            Expr::Subscript(subscript) => {
                let step = match self.container(&subscript.value)?.as_str() {
                    "tuple" => match subscript.slice.as_ref() {
                        Expr::NumberLiteral(index) => index.value.as_int()?.as_u8()?,
                        _ => return None,
                    },
                    name => value_step(name),
                };
                self.items_of(flow, &subscript.value, step)
            }
            Expr::Call(call) => {
                if let Expr::Attribute(method) = call.func.as_ref()
                    && let Some(container) = self.container(&method.value)
                {
                    return match method.attr.as_str() {
                        "get" | "pop" | "popleft" | "setdefault" => {
                            self.items_of(flow, &method.value, value_step(&container))
                        }
                        "copy" => self.origin(flow, &method.value),
                        _ => None,
                    };
                }
                let called = call_signature_details(self.model, call);
                let [only] = called.as_slice() else {
                    return None;
                };
                self.place_of(flow, &[ResolvedDefinition::Definition(only.definition?)])
                    .map(whole)
            }
            _ => None,
        }
    }

    /// The place of the items of what `expr` holds, those of its type argument `step`.
    pub(super) fn items_of(&self, flow: &Flow, expr: &Expr, step: u8) -> Option<Node> {
        let (at, mut steps) = self.origin(flow, expr)?;
        steps.push(step);
        Some((at, steps))
    }

    /// The name of the class of `expr`, a container whose items are places.
    pub(super) fn container(&self, expr: &Expr) -> Option<String> {
        let spelling = self.spelling(expr)?;
        let mut held = union_members(&spelling)
            .into_iter()
            .filter(|member| *member != "None");
        let (name, _) = container_arguments(held.next()?)?;
        held.next().is_none().then(|| name.to_owned())
    }

    /// The place of what a loop over `iter` steps through: of the keys and the values
    /// for `d.items()`.
    pub(super) fn stepped(&self, flow: &Flow, iter: &Expr) -> Vec<Option<Node>> {
        if let Expr::Call(call) = iter {
            match (call.func.as_ref(), call.arguments.args.as_ref()) {
                (Expr::Attribute(method), []) => {
                    let of = |step| self.items_of(flow, &method.value, step);
                    match method.attr.as_str() {
                        "values" => return vec![of(1)],
                        "keys" => return vec![of(0)],
                        "items" => return vec![of(0), of(1)],
                        _ => {}
                    }
                }
                (Expr::Name(name), [listed, ..]) => match name.id.as_str() {
                    "list" | "tuple" | "set" | "sorted" | "reversed" | "iter" => {
                        return self.stepped(flow, listed);
                    }
                    "enumerate" => {
                        return std::iter::once(None)
                            .chain(self.stepped(flow, listed))
                            .collect();
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        match self.container(iter).as_deref() {
            None | Some("tuple") => vec![None],
            Some(_) => vec![self.items_of(flow, iter, 0)],
        }
    }

    /// What `expr` gives, each with where it is written.
    pub(super) fn sources(&self, flow: &Flow, expr: &Expr) -> Vec<(Position, Source)> {
        let of_each = |sides: &[&Expr]| {
            sides
                .iter()
                .flat_map(|side| self.sources(flow, side))
                .collect()
        };
        match expr {
            Expr::If(either) => return of_each(&[&either.body, &either.orelse]),
            Expr::BoolOp(either) => return of_each(&either.values.iter().collect::<Vec<_>>()),
            Expr::Named(named) => return self.sources(flow, &named.value),
            Expr::BinOp(both) => {
                if let Some(made) = self.spelling(expr).as_deref().and_then(Collection::of) {
                    let left = self.sources(flow, &both.left);
                    return Self::combined_set(self.here(expr), &made.arguments, left);
                }
            }
            _ => {}
        }
        // `d.get(key, other)` is an item of the dictionary or `other`.
        if let Expr::Call(call) = expr
            && let (Expr::Attribute(method), [_, other]) =
                (call.func.as_ref(), call.arguments.args.as_ref())
            && matches!(method.attr.as_str(), "get" | "pop")
            && let Some(items) = self.origin(flow, expr)
        {
            let read = self.spelling(expr).as_deref().and_then(Collection::of);
            let arguments = read.map_or_else(String::new, |collection| collection.arguments);
            let mut sources = self.sources(flow, other);
            sources.push((self.here(expr), Source::Place(items, arguments)));
            return sources;
        }
        let written = self.here(expr);
        // Nothing comes from what never runs.
        if matches!(expr.inferred_type(self.model), Some(Type::Never)) {
            return Vec::new();
        }
        let Some(spelling) = self.spelling(expr) else {
            let source =
                empty_container(expr).map_or(Source::Unknown, |name| Source::Type(name.to_owned()));
            return vec![(written, source)];
        };
        let source = |member: &str| {
            let read = Collection::of(member).map(|read| read.arguments);
            if let Some(arguments) = read.or_else(|| holds_abstract(member).then(String::new)) {
                let origin = self.origin(flow, expr);
                return origin.map_or(Source::Unknown, |at| Source::Place(at, arguments));
            }
            // What a generator expression makes is used as an iterator.
            let made = member.strip_prefix("GeneratorType[");
            Source::Type(made.map_or_else(
                || member.to_owned(),
                |steps| {
                    let item = steps.split(", None, None]").next().unwrap_or(steps);
                    format!("Iterator[{item}]")
                },
            ))
        };
        let members = union_members(&spelling).into_iter();
        members.map(|member| (written, source(member))).collect()
    }

    /// What a set operator with items of type `items`, written at `written`, gives where
    /// its first operand is one of `left`: a set of the class of that one, and a
    /// `set` for a view of a dictionary.
    fn combined_set(
        written: Position,
        items: &str,
        left: Vec<(Position, Source)>,
    ) -> Vec<(Position, Source)> {
        left.into_iter()
            .flat_map(|(_, operand)| match operand {
                Source::Place(at, read) if read == items => vec![
                    Source::Place(at, read),
                    Source::Type(format!("set[{items}]")),
                ],
                _ => vec![Source::Unknown],
            })
            .map(|source| (written, source))
            .collect()
    }

    /// The type of `expr` as `ty` shows it, or, for an abstract collection, the types
    /// of what reaches it where those are known. A parameter that has the type of each
    /// call is what it is declared.
    pub(crate) fn known_spelling(&self, flow: &Flow, expr: &Expr) -> Option<String> {
        let shown = self.spelling(expr)?;
        let Some(collection) = union_members(&shown).into_iter().find_map(Collection::of) else {
            let origin = self.origin(flow, expr);
            // A store before it says more of the value than of the place it is read of.
            let slot = origin.as_ref().and_then(|at| flow.slot_of(at));
            if let Some(own) = slot {
                let members = union_members(&shown).into_iter();
                let held = members.map(|member| own.collection.holding(member, None));
                return Some(held.collect::<Vec<_>>().join(" | "));
            }
            let holder = origin.filter(|_| holds_abstract(&shown));
            let filled = holder.and_then(|at| flow.with_items(&shown, &at));
            return Some(filled.unwrap_or(shown));
        };
        let mut found = BTreeSet::new();
        for (written, source) in self.sources(flow, expr) {
            match source {
                Source::Type(spelling) => {
                    found.insert((written, spelling));
                }
                Source::Place(at, _)
                    if !flow.places.get(&at).is_some_and(|place| place.is_copied) =>
                {
                    match flow.reaching(&at, &collection) {
                        Some(types) => found.extend(types),
                        None => return Some(shown),
                    }
                }
                Source::Place(..) | Source::Unknown => return Some(shown),
            }
        }
        let types = distinct(found);
        Some(if types.is_empty() {
            shown
        } else {
            types.join(" | ")
        })
    }
}
