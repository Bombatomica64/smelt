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
//! A class gets behind an interface only where the program uses the class as a value,
//! whatever the interface asks of it: a static, a static method, or the `name` every
//! class has. In a program that only builds, extends, tests for and reads members of
//! its classes the type decides `typeof`. In any other the question stays in the
//! program, and the emitter, which knows the objects behind each interface, answers it.

use std::collections::HashSet;

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    BinaryExpression, Class, ComputedMemberExpression, ExportDefaultDeclaration,
    ExportDefaultDeclarationKind, ExportNamedDeclaration, ExportSpecifier, Expression,
    IdentifierReference, ImportDefaultSpecifier, ImportSpecifier, MethodDefinition, NewExpression,
    PropertyDefinition, StaticBlock, StaticMemberExpression, TSClassImplements,
    TSInterfaceDeclaration, TSType, TSTypeAliasDeclaration, TSTypeParameterInstantiation,
    ThisExpression, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::span::SourceType;
use oxc::syntax::operator::BinaryOperator;

/// Whether a class can be the object behind an interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClassObjects {
    /// The program uses no class as a value.
    #[default]
    Unseen,
    /// It may use one.
    MaybeSeen,
}

/// What the modules `sources` (path, text) do with their classes. A module that does
/// not parse is reported when it lowers.
#[must_use]
pub fn analyze_class_objects(sources: &[(&str, &str)]) -> ClassObjects {
    let mut names = ClassNames::default();
    for (_, text) in sources {
        visit_module(text, &mut names);
    }
    if !names.has_class {
        return ClassObjects::Unseen;
    }
    let mut uses = ClassUses {
        classes: names.resolved(),
        in_static: false,
        found: false,
    };
    for (_, text) in sources {
        visit_module(text, &mut uses);
        if uses.found {
            return ClassObjects::MaybeSeen;
        }
    }
    ClassObjects::Unseen
}

/// Has `visitor` see the module `text`.
fn visit_module(text: &str, visitor: &mut impl for<'a> Visit<'a>) {
    let allocator = Allocator::default();
    let source_type = SourceType::default().with_typescript(true);
    visitor.visit_program(&Parser::new(&allocator, text, source_type).parse().program);
}

/// Collects the names a class of the program goes by.
#[derive(Default)]
struct ClassNames {
    /// Whether the program has a class, named or not.
    has_class: bool,
    /// The names of its classes; two classes of one name are one entry.
    classes: HashSet<String>,
    /// Each name an import or an export gives another name, which it follows.
    renamed: Vec<(String, String)>,
}

impl ClassNames {
    /// The names of the classes with those that imports and exports give them.
    fn resolved(mut self) -> HashSet<String> {
        loop {
            let known = self.classes.len();
            for (name, new) in &self.renamed {
                if self.classes.contains(name) {
                    self.classes.insert(new.clone());
                }
            }
            if self.classes.len() == known {
                return self.classes;
            }
        }
    }
}

/// The name a module gives its default export.
const DEFAULT: &str = "default";

impl<'a> Visit<'a> for ClassNames {
    fn visit_class(&mut self, class: &Class<'a>) {
        self.has_class = true;
        if let Some(id) = &class.id {
            self.classes.insert(id.name.to_string());
        }
        walk::walk_class(self, class);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (Some(name), Some(Expression::ClassExpression(_))) =
            (declarator.id.get_identifier_name(), &declarator.init)
        {
            self.classes.insert(name.to_string());
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_import_specifier(&mut self, specifier: &ImportSpecifier<'a>) {
        self.renamed.push((
            specifier.imported.name().to_string(),
            specifier.local.name.to_string(),
        ));
    }

    fn visit_import_default_specifier(&mut self, specifier: &ImportDefaultSpecifier<'a>) {
        self.renamed
            .push((DEFAULT.to_owned(), specifier.local.name.to_string()));
    }

    fn visit_export_specifier(&mut self, specifier: &ExportSpecifier<'a>) {
        self.renamed.push((
            specifier.local.name().to_string(),
            specifier.exported.name().to_string(),
        ));
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        match &export.declaration {
            ExportDefaultDeclarationKind::ClassDeclaration(_) => {
                self.classes.insert(DEFAULT.to_owned());
            }
            ExportDefaultDeclarationKind::Identifier(name) => {
                self.renamed
                    .push((name.name.to_string(), DEFAULT.to_owned()));
            }
            _ => {}
        }
        walk::walk_export_default_declaration(self, export);
    }
}

/// Finds a class used as a value: anywhere but as the class of a `new`, a base class,
/// the right side of an `instanceof` or the object of a member.
struct ClassUses {
    /// The names a class goes by.
    classes: HashSet<String>,
    /// Whether `this` is a class.
    in_static: bool,
    /// Whether a use was found.
    found: bool,
}

impl ClassUses {
    /// Visits `expression`, a place that takes a class by its name without using it as
    /// a value.
    fn visit_class_place(&mut self, expression: &Expression<'_>) {
        if !matches!(
            expression,
            Expression::Identifier(_) | Expression::ThisExpression(_)
        ) {
            self.visit_expression(expression);
        }
    }

    /// Has `visit` see a part of a class whose `this` is the class where `is_static`.
    fn within(&mut self, is_static: bool, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.in_static, is_static);
        visit(self);
        self.in_static = outer;
    }

    /// Visits what `class` holds.
    fn visit_class_parts(&mut self, class: &Class<'_>) {
        self.visit_decorators(&class.decorators);
        if let Some(heritage) = &class.heritage {
            self.visit_class_place(&heritage.expression);
        }
        self.visit_class_body(&class.body);
    }
}

impl<'a> Visit<'a> for ClassUses {
    fn visit_identifier_reference(&mut self, name: &IdentifierReference<'a>) {
        self.found |= self.classes.contains(name.name.as_str());
    }

    fn visit_this_expression(&mut self, _this: &ThisExpression) {
        self.found |= self.in_static;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        // An expression that is not the start of a variable is a value of its own.
        self.found |= class.is_expression();
        self.visit_class_parts(class);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let Some(Expression::ClassExpression(class)) = &declarator.init {
            self.visit_class_parts(class);
        } else {
            walk::walk_variable_declarator(self, declarator);
        }
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.visit_class_place(&new.callee);
        self.visit_arguments(&new.arguments);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        self.visit_expression(&binary.left);
        if binary.operator == BinaryOperator::Instanceof {
            self.visit_class_place(&binary.right);
        } else {
            self.visit_expression(&binary.right);
        }
    }

    /// `C.member`; and `module.C`, which names the class through its module.
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.found |= self.classes.contains(member.property.name.as_str());
        self.visit_class_place(&member.object);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        self.visit_class_place(&member.object);
        self.visit_expression(&member.expression);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.within(method.r#static, |uses| {
            walk::walk_method_definition(uses, method);
        });
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.within(property.r#static, |uses| {
            walk::walk_property_definition(uses, property);
        });
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        self.within(true, |uses| walk::walk_static_block(uses, block));
    }

    /// `export default C` only names the class.
    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if !matches!(
            export.declaration,
            ExportDefaultDeclarationKind::Identifier(_)
        ) {
            walk::walk_export_default_declaration(self, export);
        }
    }

    // `export { C }` only names the class, and a type uses no value.
    fn visit_export_named_declaration(&mut self, _export: &ExportNamedDeclaration<'a>) {}
    fn visit_ts_type(&mut self, _ty: &TSType<'a>) {}
    fn visit_ts_class_implements(&mut self, _implements: &TSClassImplements<'a>) {}
    fn visit_ts_interface_declaration(&mut self, _interface: &TSInterfaceDeclaration<'a>) {}
    fn visit_ts_type_alias_declaration(&mut self, _alias: &TSTypeAliasDeclaration<'a>) {}
    fn visit_ts_type_parameter_instantiation(&mut self, _types: &TSTypeParameterInstantiation<'a>) {
    }
}

#[cfg(test)]
mod tests {
    use super::{ClassObjects, analyze_class_objects};

    /// Every use that hands a class on, beside those that do not.
    #[test]
    fn a_class_is_seen_only_where_it_is_a_value() {
        let class = "class Pet { static make() { return new Pet(); } name = 1; }";
        let cases = [
            ("new Pet(); class Cat extends Pet {}", false),
            ("export { Pet }; Pet.make(); Pet['make']();", false),
            ("let pet: Pet | null = null; pet instanceof Pet;", false),
            ("type Of = typeof Pet; let all: Array<Pet> = [];", false),
            ("const Cat = class { me() { return this; } };", false),
            ("const seen: { name: string } = Pet;", true),
            ("use(Pet);", true),
            ("const all = [new Pet(), Pet];", true),
            ("new Map([[Pet, 1]]);", true),
            ("use(class {});", true),
            ("class Cat { static me() { return this; } }", true),
            ("import * as pets from './pets'; use(pets.Pet);", true),
            ("import Animal from './pets'; use(Animal);", false),
            (
                "export default Pet; import Animal from './pets'; Animal.make();",
                false,
            ),
            (
                "export default Pet; import Animal from './pets'; use(Animal);",
                true,
            ),
            (
                "export default class {} import Animal from './pets'; use(Animal);",
                true,
            ),
            ("export { Pet as Animal }; use(pets.Animal);", true),
            ("import { feed as give } from './food'; give(1);", false),
            ("import { Pet as Animal } from './pets'; use(Animal);", true),
        ];
        for (program, seen) in cases {
            let found = analyze_class_objects(&[("pet.ts", class), ("main.ts", program)]);
            assert_eq!(found == ClassObjects::MaybeSeen, seen, "{program}");
        }
    }
}
