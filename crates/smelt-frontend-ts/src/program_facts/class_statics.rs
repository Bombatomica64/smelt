//! Which interfaces an object that is a class can be seen through.
//!
//! ```ts
//! interface Labeled { label: string }
//! class Holder { static label = "static"; }
//! const seen: Labeled = Holder;
//! typeof seen; // "function"
//! ```
//!
//! `typeof` of an interface value is `"object"` for every object but a class (or
//! another function), so it is known before the program runs only when no class
//! has the interface's properties among its statics.

use std::collections::{HashMap, HashSet};

use oxc::allocator::Allocator;
use oxc::parser::Parser;
use oxc::span::SourceType;
use smelt_ts_model::TsTypeFacts;

use super::classes::{ClassFacts, ClassKey, collect_classes};

/// The names of the static properties of each class of the program that has some,
/// inherited ones included.
#[derive(Debug, Default, Clone)]
pub struct ClassStatics {
    /// One set for each class.
    classes: Vec<HashSet<String>>,
}

impl ClassStatics {
    /// Whether some class has every one of `properties` as a static property.
    pub(crate) fn have_all(&self, properties: &[&str]) -> bool {
        self.classes
            .iter()
            .any(|statics| properties.iter().all(|name| statics.contains(*name)))
    }
}

/// Collects the static properties of the classes of `sources` (path, text).
/// Without checker facts no class names its base, and none is collected.
#[must_use]
pub fn analyze_class_statics(
    sources: &[(&str, &str)],
    facts: Option<&TsTypeFacts>,
) -> ClassStatics {
    let Some(facts) = facts else {
        return ClassStatics::default();
    };
    if !sources.iter().any(|(_, text)| text.contains("static")) {
        return ClassStatics::default();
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
    let by_key: HashMap<&ClassKey, &ClassFacts> =
        classes.iter().map(|class| (&class.key, class)).collect();
    let with_inherited = |class: &ClassFacts| {
        let mut names: HashSet<String> = class.statics.iter().cloned().collect();
        let mut seen = HashSet::from([&class.key]);
        let mut base = class.base.as_ref();
        while let Some(parent) = base.and_then(|key| by_key.get(key)) {
            if !seen.insert(&parent.key) {
                break;
            }
            names.extend(parent.statics.iter().cloned());
            base = parent.base.as_ref();
        }
        names
    };
    ClassStatics {
        classes: classes
            .iter()
            .map(with_inherited)
            .filter(|names| !names.is_empty())
            .collect(),
    }
}
