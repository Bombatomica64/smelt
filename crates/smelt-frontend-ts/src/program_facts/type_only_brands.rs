//! Type-only brands: the whole-program fact behind decision G of
//! `docs/design/decisions-2026-12.md`.
//!
//! An intersection `C & B` of a class `C` with a structural type `B` whose
//! extra members nothing ever produces (hono's `Response & TypedResponse<T>`,
//! whose `_data`/`_status`/`_format` exist only for inference) holds, at run
//! time, exactly the `C` instance some `as any` cast labelled with `B`. A hand
//! port types it as `C`. Smelt may do the same when the program can observe no
//! difference: no code reads, writes, destructures, tests or defines a
//! property under one of `B`'s extra names, so every one of them is `undefined`
//! in JavaScript and absent from every enumeration, as it is on the `C`
//! instance.
//!
//! This module answers the program-wide half of that question once, before
//! any module is lowered: which property names the program TOUCHES at the
//! value level, which declarations are classes (and what each declares), and
//! which interfaces are plain property bags (and what their members are). The
//! lowering of each intersection
//! (`lowering::ty::annotations::brand_intersections`) combines it with the
//! checker's type of the intersection's members.
//!
//! A property name is touched when it appears, anywhere outside a type, as:
//!
//! * a member access `x.k` or `x?.k` (a read, a write, a call, a `delete`);
//! * a computed access or computed key whose key is a literal (`x["k"]`) or
//!   whose checker type is a set of literals (`x[key]` with
//!   `key: "k" | "j"`, a type parameter bounded by one, a `keyof`);
//! * a key of an object literal, of a destructuring pattern, of a class
//!   member, or a constructor parameter property;
//! * a string literal or a substitution-free template in any other value
//!   position (`"k" in x`, `Reflect.get(x, "k")`, `Object.defineProperty(x,
//!   "k", ..)`, a helper taking the key as an argument).
//!
//! The scan is flow-insensitive and keyed by spelling only, so it
//! over-approximates: a name used on some unrelated object counts too, which
//! only keeps an intersection on its existing lowering. A computed access
//! whose key is a plain `string` touches nothing: strict TypeScript rejects
//! such a read of a class-and-brand value (TS7053), so it only happens on a
//! view (`any`, a record) that sees the run-time object, which holds no brand
//! member in either language. Without checker facts for every TypeScript
//! source, or when one fails to parse, nothing qualifies.

use std::collections::{HashMap, HashSet};

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    AssignmentTargetPropertyIdentifier, ComputedMemberExpression, Expression, FormalParameter,
    PropertyKey, StaticMemberExpression, StringLiteral, TSInterfaceDeclaration, TSSignature,
    TSType, TSTypeAliasDeclaration, TSTypeAnnotation, TSTypeParameterDeclaration,
    TSTypeParameterInstantiation, TemplateLiteral,
};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::{ParseOptions, Parser};
use oxc::span::{GetSpan, SourceType};
use smelt_ts_model::model::TsSymbolRef;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::classes::{ClassKey, class_key_at, collect_classes, symbol_key};

/// What one declared class contributes to the rule: its members and base.
#[derive(Debug, Clone, Default)]
struct ClassMembers {
    /// Every instance member name it declares.
    members: HashSet<String>,
    /// Its base class, as the checker names it.
    base: Option<ClassKey>,
    /// Whether it extends a value the checker names no class for.
    base_unknown: bool,
}

/// What one declared interface contributes: its member names, the interfaces
/// it extends, and whether it is something other than a property bag.
#[derive(Debug, Clone, Default)]
struct InterfaceMembers {
    /// Property and method names, over every merged declaration.
    members: HashSet<String>,
    /// The interfaces it extends, as the checker names them (`None`: an
    /// extended type the checker does not name).
    extends: Vec<Option<ClassKey>>,
    /// Whether some declaration has an index, call or construct signature, or
    /// a computed key that names no fixed property.
    opaque: bool,
}

/// The program-wide facts of decision G (see the module documentation).
#[derive(Debug, Default, Clone)]
pub struct TypeOnlyBrands {
    /// Whether the scan saw every TypeScript source with checker facts.
    complete: bool,
    /// The property names the program touches at the value level.
    touched: HashSet<String>,
    /// The program's classes, by checker identity.
    classes: HashMap<ClassKey, ClassMembers>,
    /// The program's interfaces, by checker identity.
    interfaces: HashMap<ClassKey, InterfaceMembers>,
}

impl TypeOnlyBrands {
    /// Whether the facts are usable at all: every TypeScript source was
    /// scanned with checker facts.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Whether `symbol` (a checker `Named` type's symbol) is a class the
    /// program declares.
    #[must_use]
    pub fn is_program_class(&self, symbol: &TsSymbolRef) -> bool {
        symbol_key(symbol).is_some_and(|key| self.classes.contains_key(&key))
    }

    /// Whether a property named `name` of a value typed `class & brand` is
    /// one the program can never observe on the brand side: no code touches
    /// the name, or the class itself declares it (`class` is `None` for a
    /// modeled host class, whose members the program does not declare).
    #[must_use]
    pub fn brand_key_is_unobserved(&self, class: Option<&TsSymbolRef>, name: &str) -> bool {
        if !self.touched.contains(name) {
            return true;
        }
        let mut current = class.and_then(symbol_key);
        let mut seen = HashSet::new();
        while let Some(key) = current.take() {
            let Some(declared) = self.classes.get(&key) else {
                return false;
            };
            if !seen.insert(key) {
                return false;
            }
            if declared.members.contains(name) {
                return true;
            }
            if declared.base_unknown {
                return false;
            }
            current.clone_from(&declared.base);
        }
        false
    }

    /// The member names of the program interface `symbol` names, its
    /// extended interfaces' included; `None` when it is not a program
    /// interface or is more than a property bag (see [`InterfaceMembers`]).
    #[must_use]
    pub fn interface_members(&self, symbol: &TsSymbolRef) -> Option<Vec<String>> {
        let mut names = Vec::new();
        let mut pending = vec![symbol_key(symbol)?];
        let mut seen = HashSet::new();
        while let Some(key) = pending.pop() {
            if !seen.insert(key.clone()) {
                continue;
            }
            let interface = self.interfaces.get(&key)?;
            if interface.opaque {
                return None;
            }
            names.extend(interface.members.iter().cloned());
            for parent in &interface.extends {
                pending.push(parent.clone()?);
            }
        }
        names.sort();
        names.dedup();
        Some(names)
    }
}

/// Scans `sources` (path, text) for the facts of decision G; see the module
/// documentation.
#[must_use]
pub fn analyze_type_only_brands(
    sources: &[(&str, &str)],
    facts: Option<&TsTypeFacts>,
) -> TypeOnlyBrands {
    let Some(facts) = facts else {
        return TypeOnlyBrands::default();
    };
    let mut brands = TypeOnlyBrands {
        complete: true,
        ..TypeOnlyBrands::default()
    };
    for (path, text) in sources {
        if is_declaration_path(path) {
            continue;
        }
        if !facts.has_file(path) {
            return TypeOnlyBrands::default();
        }
        let allocator = Allocator::default();
        let parsed = Parser::new(
            &allocator,
            text,
            SourceType::default().with_typescript(true),
        )
        .with_options(ParseOptions::default())
        .parse();
        if !parsed.diagnostics.is_empty() {
            return TypeOnlyBrands::default();
        }
        let mut classes = Vec::new();
        collect_classes(&parsed.program, path, facts, &mut classes);
        for class in classes {
            let entry = brands.classes.entry(class.key).or_default();
            entry.members.extend(class.members);
            entry.base = class.base;
            entry.base_unknown = class.base_unknown;
        }
        Scanner {
            facts,
            path,
            brands: &mut brands,
        }
        .visit_program(&parsed.program);
    }
    brands
}

/// Whether `path` is a declaration file (types only, no value code).
fn is_declaration_path(path: &str) -> bool {
    path.ends_with(".d.ts") || path.ends_with(".d.mts") || path.ends_with(".d.cts")
}

/// The literal property names checker type `id` denotes: a string or number
/// literal, a union of them, an enum member, or a type parameter bounded by
/// one. Any other key type names no fixed property (an empty list).
fn literal_key_names(facts: &TsTypeFacts, id: TsTypeId, depth: usize, out: &mut Vec<String>) {
    let Some(ty) = facts.types.get(id) else {
        return;
    };
    if depth > 16 {
        return;
    }
    match &ty.kind {
        TsTypeKind::StringLiteral(name) => out.push(name.clone()),
        TsTypeKind::NumberLiteral(value) => out.push(js_number_key(*value)),
        TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => {
            for member in members {
                literal_key_names(facts, *member, depth + 1, out);
            }
        }
        TsTypeKind::EnumMember { value, .. } => literal_key_names(facts, *value, depth + 1, out),
        TsTypeKind::TypeParameter {
            constraint: Some(constraint),
            ..
        } => literal_key_names(facts, *constraint, depth + 1, out),
        _ => {}
    }
}

/// The property name JavaScript gives a number key (`1` is `"1"`).
fn js_number_key(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

/// Collects the touched names and the interfaces of one module.
struct Scanner<'facts, 'out> {
    /// The checker's types.
    facts: &'facts TsTypeFacts,
    /// The module's path in the facts.
    path: &'out str,
    /// Where the facts go.
    brands: &'out mut TypeOnlyBrands,
}

impl Scanner<'_, '_> {
    /// Marks a name touched.
    fn touch(&mut self, name: &str) {
        if !self.brands.touched.contains(name) {
            self.brands.touched.insert(name.to_owned());
        }
    }

    /// Marks the names a computed key may take: its literal value, or the
    /// literal names of its checker type.
    fn touch_key_expression(&mut self, key: &Expression<'_>) {
        match key.get_inner_expression() {
            // Walking the literal touches it.
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => {}
            Expression::NumericLiteral(number) => self.touch(&js_number_key(number.value)),
            other => {
                let span = other.span();
                let Some(id) = self.facts.type_id_at(self.path, span.start, span.end) else {
                    return;
                };
                let mut names = Vec::new();
                literal_key_names(self.facts, id, 0, &mut names);
                for name in names {
                    self.touch(&name);
                }
            }
        }
    }
}

impl Scanner<'_, '_> {
    /// The identity of the class or interface the type node at `span` names.
    fn named_key_at_type_node(&self, span: oxc::span::Span) -> Option<ClassKey> {
        let ty = self.facts.type_node_at(self.path, span.start, span.end)?;
        match &ty.kind {
            TsTypeKind::Named { symbol, .. } => symbol_key(symbol),
            _ => class_key_at(self.facts, self.path, span.start, span.end),
        }
    }
}

impl<'a> Visit<'a> for Scanner<'_, '_> {
    /// `x.k` touches `k`.
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.touch(member.property.name.as_str());
        walk::walk_static_member_expression(self, member);
    }

    /// `x[key]` touches the names `key` may be.
    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        self.touch_key_expression(&member.expression);
        walk::walk_computed_member_expression(self, member);
    }

    /// Keys of object literals, destructuring patterns and class members.
    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        match key {
            PropertyKey::StaticIdentifier(identifier) => self.touch(identifier.name.as_str()),
            PropertyKey::PrivateIdentifier(_) => {}
            _ => {
                if let Some(expression) = key.as_expression() {
                    self.touch_key_expression(expression);
                }
            }
        }
        walk::walk_property_key(self, key);
    }

    /// `({ k } = value)` touches `k`.
    fn visit_assignment_target_property_identifier(
        &mut self,
        target: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.touch(target.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, target);
    }

    /// A constructor parameter property declares an instance member.
    fn visit_formal_parameter(&mut self, param: &FormalParameter<'a>) {
        if (param.accessibility.is_some() || param.readonly)
            && let Some(name) = param.pattern.get_identifier_name()
        {
            self.touch(name.as_str());
        }
        walk::walk_formal_parameter(self, param);
    }

    /// A string in value position may be a key.
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if let Some(text) = literal.value.as_str() {
            self.touch(text);
        }
    }

    /// A template without substitutions is a string.
    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        if template.expressions.is_empty()
            && let Some(cooked) = template.quasis.first().and_then(|quasi| quasi.value.cooked)
            && let Some(text) = cooked.as_str()
        {
            self.touch(text);
        }
        walk::walk_template_literal(self, template);
    }

    /// Records the interface; its members are types, not touches.
    fn visit_ts_interface_declaration(&mut self, interface: &TSInterfaceDeclaration<'a>) {
        let span = interface.id.span;
        let Some(key) = class_key_at(self.facts, self.path, span.start, span.end) else {
            return;
        };
        let mut members = HashSet::new();
        let mut opaque = false;
        for signature in &interface.body.body {
            let member_key = match signature {
                TSSignature::TSPropertySignature(property) => &property.key,
                TSSignature::TSMethodSignature(method) => &method.key,
                _ => {
                    opaque = true;
                    continue;
                }
            };
            match member_key
                .static_name()
                .and_then(oxc::ast::StaticPropertyName::into_cow_str)
            {
                Some(name) => {
                    members.insert(name.into_owned());
                }
                None => opaque = true,
            }
        }
        let extends = interface
            .extends
            .iter()
            .map(|heritage| self.named_key_at_type_node(heritage.span))
            .collect::<Vec<_>>();
        let entry = self.brands.interfaces.entry(key).or_default();
        entry.members.extend(members);
        entry.extends.extend(extends);
        entry.opaque |= opaque;
    }

    /// Types touch nothing.
    fn visit_ts_type(&mut self, _ty: &TSType<'a>) {}

    /// Types touch nothing.
    fn visit_ts_type_annotation(&mut self, _annotation: &TSTypeAnnotation<'a>) {}

    /// Types touch nothing.
    fn visit_ts_type_alias_declaration(&mut self, _alias: &TSTypeAliasDeclaration<'a>) {}

    /// Types touch nothing.
    fn visit_ts_type_parameter_declaration(&mut self, _params: &TSTypeParameterDeclaration<'a>) {}

    /// Types touch nothing.
    fn visit_ts_type_parameter_instantiation(&mut self, _args: &TSTypeParameterInstantiation<'a>) {}
}
