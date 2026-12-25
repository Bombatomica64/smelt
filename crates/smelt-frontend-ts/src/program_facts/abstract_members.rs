//! Abstract properties that a subclass computes, and fields that answer an
//! abstract accessor.
//!
//! TypeScript lets a subclass answer an abstract member either way:
//!
//! ```ts
//! abstract class Source { abstract readonly next: number; }
//! class Counter extends Source { taken = 0; get next() { return ++this.taken; } }
//! class Fixed extends Source { next = 9; }
//! ```
//!
//! A read of `source.next` finds the nearest property of the instance: the
//! getter of a `Counter`, the field of a `Fixed`. In Rust a member read through
//! the base is either a stored field or a call the class handle dispatches, and
//! the base's declaration decides which. So the program's classes are read
//! before any is lowered, and two rewrites make them agree:
//!
//! * an abstract property that some subclass answers with an accessor is an
//!   abstract accessor: `abstract get next(): number`, and a setter unless it
//!   is `readonly`;
//! * a field (or parameter property) that answers an abstract accessor keeps
//!   its storage and gets an accessor over it, which a read through the base
//!   calls. The class's own reads and writes find the field first.
//!
//! TypeScript refuses the same mix where the base member is not abstract
//! (TS2610, TS2611), so nothing else needs it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use oxc::allocator::{Allocator, CloneIn, TakeIn};
use oxc::ast::ast::{
    Class, ClassElement, FormalParameter, MethodDefinitionKind, Program, PropertyDefinitionType,
    PropertyKey, Statement, TSType, TSTypeAnnotation,
};
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::parser::Parser;
use oxc::span::{GetSpan, SourceType, Span};
use smelt_ts_model::TsTypeFacts;

use super::classes::{ClassFacts, ClassKey, MemberForm, collect_classes};

/// The members to rewrite, by source path and the start offset of their
/// declaration.
#[derive(Debug, Default, Clone)]
pub struct AbstractMembers {
    /// Path -> the members declared in it.
    by_path: HashMap<String, HashSet<u32>>,
}

/// Decides which members of the classes of `sources` (path, text) are
/// rewritten; see the module documentation. Without checker facts no class
/// names its base, and nothing is.
#[must_use]
pub fn analyze_abstract_members(
    sources: &[(&str, &str)],
    facts: Option<&TsTypeFacts>,
) -> AbstractMembers {
    let Some(facts) = facts else {
        return AbstractMembers::default();
    };
    if !sources.iter().any(|(_, text)| text.contains("abstract")) {
        return AbstractMembers::default();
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

/// The members to rewrite among `classes`.
fn decide(classes: &[ClassFacts]) -> AbstractMembers {
    let by_key: HashMap<&ClassKey, &ClassFacts> =
        classes.iter().map(|class| (&class.key, class)).collect();
    // The members `name` of the classes `class` extends, nearest first.
    let inherited = |class: &ClassFacts, name: &str| {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut base = class.base.as_ref();
        while let Some(parent) = base.and_then(|key| by_key.get(key)) {
            if !seen.insert(&parent.key) {
                break;
            }
            found.extend(
                parent
                    .member_forms
                    .iter()
                    .filter(|member| member.name == name)
                    .map(|member| (&parent.path, member)),
            );
            base = parent.base.as_ref();
        }
        found
    };
    let mut computed: BTreeSet<(&String, u32)> = BTreeSet::new();
    // An abstract property is an accessor when an accessor answers it, or when
    // it redeclares one that is: until nothing changes, as each can be
    // redeclared further down.
    loop {
        let before = computed.len();
        for class in classes {
            for member in &class.member_forms {
                let above = inherited(class, &member.name);
                let answers_accessor = above.iter().any(|(path, ancestor)| {
                    ancestor.form == MemberForm::AbstractAccessor
                        || computed.contains(&(*path, ancestor.start))
                });
                let is_accessor = match member.form {
                    MemberForm::Accessor | MemberForm::AbstractAccessor => true,
                    MemberForm::AbstractProperty => {
                        if answers_accessor {
                            computed.insert((&class.path, member.start));
                        }
                        computed.contains(&(&class.path, member.start))
                    }
                    MemberForm::Field => false,
                };
                if is_accessor {
                    computed.extend(
                        above
                            .iter()
                            .filter(|(_, ancestor)| ancestor.form == MemberForm::AbstractProperty)
                            .map(|(path, ancestor)| (*path, ancestor.start)),
                    );
                }
            }
        }
        if computed.len() == before {
            break;
        }
    }
    let mut result = AbstractMembers::default();
    let mut rewrite = |path: &String, start: u32| {
        result
            .by_path
            .entry(path.clone())
            .or_default()
            .insert(start);
    };
    for (path, start) in &computed {
        rewrite(path, *start);
    }
    for class in classes {
        for member in &class.member_forms {
            if member.form == MemberForm::Field
                && inherited(class, &member.name)
                    .iter()
                    .any(|(path, ancestor)| {
                        ancestor.form == MemberForm::AbstractAccessor
                            || computed.contains(&(*path, ancestor.start))
                    })
            {
                rewrite(&class.path, member.start);
            }
        }
    }
    result
}

impl AbstractMembers {
    /// Rewrites the members of `program` (declared in `path`) as the module
    /// documentation says.
    pub fn rewrite<'a>(&self, program: &mut Program<'a>, allocator: &'a Allocator, path: &str) {
        if let Some(starts) = self.by_path.get(path) {
            Rewriter { starts, allocator }.visit_program(program);
        }
    }
}

/// Rewrites the members declared at `starts`.
struct Rewriter<'s, 'a> {
    /// The start offsets of the declarations.
    starts: &'s HashSet<u32>,
    /// The module's arena.
    allocator: &'a Allocator,
}

/// A property accessors are written for.
struct Accessed<'p, 'a> {
    /// Its name.
    name: String,
    /// Where it is named: the accessors' own place in the source.
    span: Span,
    /// Its declared type.
    annotation: Option<&'p TSTypeAnnotation<'a>>,
    /// Whether it can also be `undefined` (`note?: string`).
    optional: bool,
    /// Whether nothing can write it.
    readonly: bool,
    /// Whether the accessors have no body.
    is_abstract: bool,
}

impl<'a> Rewriter<'_, 'a> {
    /// The getter, and the setter unless it is `readonly`, of `property`.
    fn accessors(&self, property: &Accessed<'_, 'a>) -> Vec<ClassElement<'a>> {
        let key = format!("{:?}", property.name);
        let modifier = if property.is_abstract {
            "abstract "
        } else {
            ""
        };
        let body = |text: String| {
            if property.is_abstract {
                ";".to_owned()
            } else {
                format!("{{ {text} }}")
            }
        };
        // A name that is no identifier has only the bracket form.
        let field = if oxc::syntax::identifier::is_identifier_name(&property.name) {
            format!("this.{}", property.name)
        } else {
            format!("this[{key}]")
        };
        let mut text = format!(
            "{modifier}class C {{ {modifier}get {key}(): undefined | undefined{}",
            body(format!("return {field};"))
        );
        if !property.readonly {
            // Writing to a `String` cannot fail.
            let _ = write!(
                text,
                " {modifier}set {key}(value: undefined | undefined){}",
                body(format!("{field} = value;"))
            );
        }
        text.push('}');
        let source_type = SourceType::default().with_typescript(true);
        let mut parsed = Parser::new(self.allocator, self.allocator.alloc_str(&text), source_type)
            .parse()
            .program;
        At(property.span).visit_program(&mut parsed);
        let Some(Statement::ClassDeclaration(class)) = parsed.body.first_mut() else {
            return Vec::new();
        };
        let mut accessors: Vec<_> = class
            .body
            .body
            .take_in(&self.allocator)
            .into_iter()
            .collect();
        for accessor in &mut accessors {
            let ClassElement::MethodDefinition(method) = accessor else {
                continue;
            };
            let slot = if method.kind == MethodDefinitionKind::Get {
                &mut method.value.return_type
            } else if let Some(value) = method.value.params.items.first_mut() {
                &mut value.type_annotation
            } else {
                continue;
            };
            let declared = property
                .annotation
                .map(|annotation| annotation.clone_in(self.allocator));
            match (
                declared,
                slot.as_mut().map(|union| &mut union.type_annotation),
            ) {
                // `note?: string` is `string | undefined`: the declared type
                // takes the first place in the template's union.
                (Some(declared), Some(TSType::TSUnionType(union))) if property.optional => {
                    if let Some(first) = union.types.first_mut() {
                        *first = declared.type_annotation;
                    }
                }
                (declared, _) => {
                    *slot = declared
                        .map(|annotation| oxc::allocator::Box::new_in(annotation, &self.allocator));
                }
            }
        }
        accessors
    }

    /// The accessors over the parameter property `parameter`.
    fn parameter_accessors(&self, parameter: &FormalParameter<'a>) -> Vec<ClassElement<'a>> {
        parameter
            .pattern
            .get_identifier_name()
            .map_or_default(|name| {
                self.accessors(&Accessed {
                    name: name.to_string(),
                    span: parameter.pattern.span(),
                    annotation: parameter.type_annotation.as_deref(),
                    optional: parameter.optional,
                    readonly: parameter.readonly,
                    is_abstract: false,
                })
            })
    }
}

impl<'a> VisitMut<'a> for Rewriter<'_, 'a> {
    /// Rewrites the class's members, then its nested classes.
    fn visit_class(&mut self, class: &mut Class<'a>) {
        let elements = class.body.body.take_in(&self.allocator);
        let mut added = Vec::new();
        for element in elements {
            match &element {
                ClassElement::PropertyDefinition(property)
                    if self.starts.contains(&property.span.start) =>
                {
                    let is_abstract =
                        property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition;
                    let accessors = property_name(&property.key).map(|name| {
                        self.accessors(&Accessed {
                            name,
                            span: property.key.span(),
                            annotation: property.type_annotation.as_deref(),
                            optional: property.optional,
                            readonly: property.readonly,
                            is_abstract,
                        })
                    });
                    added.extend(accessors.into_iter().flatten());
                    if is_abstract {
                        continue;
                    }
                }
                ClassElement::MethodDefinition(method)
                    if method.kind == MethodDefinitionKind::Constructor =>
                {
                    for parameter in &method.value.params.items {
                        if self.starts.contains(&parameter.span.start) {
                            added.extend(self.parameter_accessors(parameter));
                        }
                    }
                }
                _ => {}
            }
            class.body.body.push(element);
        }
        class.body.body.extend(added);
        walk_mut::walk_class(self, class);
    }
}

/// The UTF-8 name of a non-computed key.
fn property_name(key: &PropertyKey<'_>) -> Option<String> {
    key.static_name()?
        .into_cow_str()
        .map(std::borrow::Cow::into_owned)
}

/// Gives every node it visits one place in the source.
struct At(Span);

impl VisitMut<'_> for At {
    /// Moves the node to the place.
    fn visit_span(&mut self, span: &mut Span) {
        *span = self.0;
    }
}
