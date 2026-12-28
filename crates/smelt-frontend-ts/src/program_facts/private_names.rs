//! Private names that a class and one it extends both declare.
//!
//! `#id` names a member of the class body that declares it, so these are two
//! members of one instance:
//!
//! ```ts
//! class Animal { #id = 1; id() { return this.#id; } }
//! class Dog extends Animal { #id = "two"; own() { return this.#id; } }
//! ```
//!
//! A class's layout holds its base's members beside its own, by name. So the
//! program's classes are read before any is lowered, and a private name that a
//! base declares too is spelled apart in the class below: `#id` becomes
//! `#id@1`, with the number of classes above that declare it. No source can
//! spell that, and [`smelt_hir::declared_private_name`] gives the source's spelling back.

use std::collections::{HashMap, HashSet};

use oxc::allocator::Allocator;
use oxc::ast::ast::{Class, PrivateIdentifier, Program};
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::parser::Parser;
use oxc::span::SourceType;
use smelt_ts_model::TsTypeFacts;

use super::classes::{ClassFacts, ClassKey, collect_classes, private_names};

/// The classes that declare a private name of a class they extend.
#[derive(Debug, Default, Clone)]
pub struct PrivateNames {
    /// Path -> the start of a class -> its shared names, and how many classes
    /// above declare each.
    by_path: HashMap<String, HashMap<u32, HashMap<String, usize>>>,
}

/// Finds the private names of the classes of `sources` (path, text) that a base
/// declares too. Without checker facts no class names its base, and none is
/// found.
#[must_use]
pub fn analyze_private_names(
    sources: &[(&str, &str)],
    facts: Option<&TsTypeFacts>,
) -> PrivateNames {
    let Some(facts) = facts else {
        return PrivateNames::default();
    };
    // The class below names a base and spells the name in one text.
    if !sources
        .iter()
        .any(|(_, text)| text.contains("extends") && text.contains('#'))
    {
        return PrivateNames::default();
    }
    let mut classes = Vec::new();
    for (path, text) in sources {
        let allocator = Allocator::default();
        let source_type = SourceType::default().with_typescript(true);
        let parsed = Parser::new(&allocator, text, source_type).parse();
        if parsed.diagnostics.is_empty() && facts.has_file(path) {
            collect_classes(&parsed.program, path, facts, &mut classes);
        }
    }
    decide(&classes)
}

/// The shared private names among `classes`.
fn decide(classes: &[ClassFacts]) -> PrivateNames {
    let by_key: HashMap<&ClassKey, &ClassFacts> =
        classes.iter().map(|class| (&class.key, class)).collect();
    let mut result = PrivateNames::default();
    for class in classes {
        let mut above: HashMap<String, usize> = HashMap::new();
        let mut seen = HashSet::from([&class.key]);
        let mut base = class.base.as_ref();
        while let Some(parent) = base.and_then(|key| by_key.get(key)) {
            if !seen.insert(&parent.key) {
                break;
            }
            for name in parent.private_names.intersection(&class.private_names) {
                *above.entry(name.clone()).or_default() += 1;
            }
            base = parent.base.as_ref();
        }
        if !above.is_empty() {
            result
                .by_path
                .entry(class.path.clone())
                .or_default()
                .insert(class.start, above);
        }
    }
    result
}

impl PrivateNames {
    /// Spells the shared private names of the classes of `program` (declared in
    /// `path`) apart, as the module documentation says.
    pub fn rewrite<'a>(&self, program: &mut Program<'a>, allocator: &'a Allocator, path: &str) {
        if let Some(classes) = self.by_path.get(path) {
            Rewriter {
                classes,
                bodies: Vec::new(),
                allocator,
            }
            .visit_program(program);
        }
    }
}

/// Renames the private names of the classes at `classes`.
struct Rewriter<'s, 'a> {
    /// The classes with shared names, by the start of the class.
    classes: &'s HashMap<u32, HashMap<String, usize>>,
    /// The class bodies around the current node, innermost last: every private
    /// name each declares, and its level.
    bodies: Vec<HashMap<String, usize>>,
    /// The module's arena.
    allocator: &'a Allocator,
}

impl<'a> VisitMut<'a> for Rewriter<'_, 'a> {
    /// Renames within the class body, which its own names are in scope of.
    fn visit_class(&mut self, class: &mut Class<'a>) {
        let levels = self.classes.get(&class.span.start);
        let body = private_names(class)
            .into_iter()
            .map(|name| {
                let level = levels.and_then(|shared| shared.get(&name)).copied();
                (name, level.unwrap_or(0))
            })
            .collect();
        self.bodies.push(body);
        walk_mut::walk_class(self, class);
        self.bodies.pop();
    }

    /// Spells a name after the innermost class that declares it.
    fn visit_private_identifier(&mut self, identifier: &mut PrivateIdentifier<'a>) {
        let level = self
            .bodies
            .iter()
            .rev()
            .find_map(|body| body.get(identifier.name.as_str()));
        if let Some(level @ 1..) = level {
            let spelled = smelt_hir::shared_private_name(identifier.name.as_str(), *level);
            identifier.name = self.allocator.alloc_str(&spelled).into();
        }
    }
}
