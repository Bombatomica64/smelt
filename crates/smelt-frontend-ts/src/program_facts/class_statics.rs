//! Whether an object seen through an interface can be a class.
//!
//! ```ts
//! interface Labeled { label: string }
//! class Holder { static label = "static"; }
//! const seen: Labeled = Holder;
//! typeof seen; // "function"
//! ```
//!
//! `typeof` of an interface value is `"object"` for every record and every instance.
//! A class seen through an interface keeps its own answer only where the emitter
//! gives it a view of its static properties, so in a program where no class has one
//! the type decides `typeof`. In any other the question stays in the program, and the
//! emitter, which knows the objects behind each interface, answers it.
//!
//! A class seen through an interface that asks for a static method, or for the `name`
//! or `length` every class has, is still a copy, whose `typeof` is `"object"`.

use oxc::allocator::Allocator;
use oxc::ast::ast::{ClassElement, MethodDefinitionKind};
use oxc::ast_visit::Visit;
use oxc::parser::Parser;
use oxc::span::SourceType;

/// Whether a class can be the object behind an interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClassObjects {
    /// No class has a static property, so no view of a class exists.
    #[default]
    Unseen,
    /// A class has one.
    MaybeSeen,
}

/// What the classes of `sources` (path, text) say, an accessor being a property
/// too. A module that does not parse is reported when it lowers.
#[must_use]
pub fn analyze_class_objects(sources: &[(&str, &str)]) -> ClassObjects {
    let has_static = sources
        .iter()
        .filter(|(_, text)| text.contains("static"))
        .any(|(_, text)| {
            let allocator = Allocator::default();
            let source_type = SourceType::default().with_typescript(true);
            let parsed = Parser::new(&allocator, text, source_type).parse();
            let mut finder = StaticProperties::default();
            finder.visit_program(&parsed.program);
            finder.found
        });
    if has_static {
        ClassObjects::MaybeSeen
    } else {
        ClassObjects::Unseen
    }
}

/// Finds a static property.
#[derive(Default)]
struct StaticProperties {
    /// Whether one was found.
    found: bool,
}

impl<'a> Visit<'a> for StaticProperties {
    /// Records a static property of a class.
    fn visit_class_element(&mut self, element: &ClassElement<'a>) {
        self.found |= match element {
            ClassElement::PropertyDefinition(property) => property.r#static,
            ClassElement::AccessorProperty(accessor) => accessor.r#static,
            ClassElement::MethodDefinition(method) => {
                method.r#static && method.kind != MethodDefinitionKind::Method
            }
            _ => false,
        };
        oxc::ast_visit::walk::walk_class_element(self, element);
    }
}
