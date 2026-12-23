//! Which type aliases are recursive, and which object types written in place
//! lie on the cycle.
//!
//! `type E = { k: "n"; v: number } | { k: "g"; o: E }` is one type that refers
//! to itself. Its second arm is an object type with no name of its own, and a
//! struct whose name is derived from its field types cannot be the field of
//! itself: each lowering of the alias would see the struct of the lowering
//! before and mint another one. Such an object type is therefore named by its
//! declaration (`lowering::decls::anonymous_record`), and this module says which
//! object types those are.
//!
//! An alias refers to every alias its right-hand side names, in this module or
//! through an import. The aliases of one strongly connected component of that
//! graph are one recursion, and an object type of one of them is on the cycle
//! when it names an alias of the component. An alias of a plain object type
//! (`type L = { next: L | null }`) is no part of the graph: it lowers to an
//! interface, whose name is already its declaration's.
//!
//! A recursion that passes a growing type argument (`T<X[]>` inside `T<X>`)
//! describes endlessly many types, which no set of Rust definitions can be. Its
//! object types stay named by their fields.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the module graph and lowering read them; `pub` here would be an unreachable_pub"
)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use oxc::ast::StaticPropertyName;
use oxc::ast::ast::{
    Program, PropertyKey, TSIntersectionType, TSMethodSignature, TSPropertySignature, TSSignature,
    TSTupleType, TSType, TSTypeAliasDeclaration, TSTypeLiteral, TSTypeName,
    TSTypeParameterInstantiation, TSTypeReference, TSUnionType,
};
use oxc::ast_visit::{Visit, walk};

use crate::context::ModuleKey;

/// One type alias a module declares, at any depth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AliasDeclaration {
    /// The name it is declared by.
    name: String,
    /// Where the declaration starts in the source.
    start: u32,
    /// Its type parameters, in declaration order.
    params: Vec<String>,
    /// The types its right-hand side names.
    references: Vec<Reference>,
    /// The object types of its right-hand side.
    literals: Vec<LiteralPlace>,
    /// Whether it declares a plain object type, which lowers to an interface.
    is_interface: bool,
}

/// Where an object type stands in the right-hand side of an alias.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LiteralPlace {
    /// Where it starts in the source.
    start: u32,
    /// Where it ends in the source.
    end: u32,
    /// The steps from the alias to it: `|1.o` is the property `o` of the second
    /// arm. No edit elsewhere in the file changes them.
    path: String,
}

/// One type name in the right-hand side of an alias.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reference {
    /// The name as written, dotted when qualified.
    path: String,
    /// Where it starts in the source.
    start: u32,
    /// Whether a type argument holds a parameter of the alias inside another
    /// type (`T<X[]>`).
    grows: bool,
}

impl AliasDeclaration {
    /// Every type alias `program` declares.
    pub(crate) fn collect(program: &Program<'_>) -> Vec<Self> {
        let mut collector = Collector::default();
        collector.visit_program(program);
        collector.declarations
    }
}

/// Collects the aliases of a module.
#[derive(Default)]
struct Collector {
    /// The aliases found.
    declarations: Vec<AliasDeclaration>,
}

impl<'a> Visit<'a> for Collector {
    fn visit_ts_type_alias_declaration(&mut self, alias: &TSTypeAliasDeclaration<'a>) {
        let mut body = AliasBody {
            params: alias
                .type_parameters
                .iter()
                .flat_map(|params| &params.params)
                .map(|param| param.name.name.to_string())
                .collect(),
            references: Vec::new(),
            literals: Vec::new(),
            path: String::new(),
        };
        body.visit_ts_type(&alias.type_annotation);
        self.declarations.push(AliasDeclaration {
            name: alias.id.name.to_string(),
            start: alias.span.start,
            params: body.params,
            references: body.references,
            literals: body.literals,
            is_interface: is_plain_object_type(&alias.type_annotation),
        });
    }
}

/// Whether `ty` is an object type of properties and methods only.
fn is_plain_object_type(ty: &TSType<'_>) -> bool {
    matches!(ty, TSType::TSTypeLiteral(literal)
    if !literal.members.is_empty()
        && literal.members.iter().all(|member| matches!(
            member,
            TSSignature::TSPropertySignature(_) | TSSignature::TSMethodSignature(_)
        )))
}

/// The name a property key adds to a path; empty when only the program run
/// knows it.
fn key_step(key: &PropertyKey<'_>) -> String {
    key.static_name()
        .and_then(StaticPropertyName::into_cow_str)
        .map_or_else(String::new, std::borrow::Cow::into_owned)
}

/// What the right-hand side of one alias names.
struct AliasBody {
    /// The alias's type parameters.
    params: Vec<String>,
    /// The type names found.
    references: Vec<Reference>,
    /// The object types found.
    literals: Vec<LiteralPlace>,
    /// The steps to the type being visited ([`LiteralPlace::path`]).
    path: String,
}

impl AliasBody {
    /// Visit what is one step further in.
    fn step(&mut self, step: &str, visit: impl FnOnce(&mut Self)) {
        let outer = self.path.len();
        self.path.push_str(step);
        visit(self);
        self.path.truncate(outer);
    }
}

impl<'a> Visit<'a> for AliasBody {
    fn visit_ts_type_literal(&mut self, literal: &TSTypeLiteral<'a>) {
        // Steps no name or number tells apart (the branches of a conditional
        // type) end in how many came before.
        let same = self
            .literals
            .iter()
            .filter(|place| {
                place
                    .path
                    .strip_prefix(self.path.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('#'))
            })
            .count();
        let ordinal = if same == 0 {
            String::new()
        } else {
            format!("#{same}")
        };
        self.step(&ordinal, |body| {
            body.literals.push(LiteralPlace {
                start: literal.span.start,
                end: literal.span.end,
                path: body.path.clone(),
            });
            walk::walk_ts_type_literal(body, literal);
        });
    }

    fn visit_ts_union_type(&mut self, union: &TSUnionType<'a>) {
        for (index, arm) in union.types.iter().enumerate() {
            self.step(&format!("|{index}"), |body| body.visit_ts_type(arm));
        }
    }

    fn visit_ts_intersection_type(&mut self, intersection: &TSIntersectionType<'a>) {
        for (index, part) in intersection.types.iter().enumerate() {
            self.step(&format!("&{index}"), |body| body.visit_ts_type(part));
        }
    }

    fn visit_ts_type_parameter_instantiation(
        &mut self,
        arguments: &TSTypeParameterInstantiation<'a>,
    ) {
        for (index, argument) in arguments.params.iter().enumerate() {
            self.step(&format!("<{index}"), |body| body.visit_ts_type(argument));
        }
    }

    fn visit_ts_tuple_type(&mut self, tuple: &TSTupleType<'a>) {
        for (index, element) in tuple.element_types.iter().enumerate() {
            self.step(&format!("[{index}"), |body| {
                body.visit_ts_tuple_element(element);
            });
        }
    }

    fn visit_ts_property_signature(&mut self, property: &TSPropertySignature<'a>) {
        let name = key_step(&property.key);
        self.step(&format!(".{name}"), |body| {
            walk::walk_ts_property_signature(body, property);
        });
    }

    fn visit_ts_method_signature(&mut self, method: &TSMethodSignature<'a>) {
        let name = key_step(&method.key);
        self.step(&format!(".{name}()"), |body| {
            walk::walk_ts_method_signature(body, method);
        });
    }

    fn visit_ts_type_reference(&mut self, reference: &TSTypeReference<'a>) {
        if let Some(path) = type_name_path(&reference.type_name)
            && !self.params.contains(&path)
        {
            let grows = reference.type_arguments.iter().any(|arguments| {
                arguments
                    .params
                    .iter()
                    .any(|argument| nests_param(argument, &self.params))
            });
            self.references.push(Reference {
                path,
                start: reference.span.start,
                grows,
            });
        }
        walk::walk_ts_type_reference(self, reference);
    }
}

/// The dotted spelling of a type name; `None` for `this`.
fn type_name_path(name: &TSTypeName<'_>) -> Option<String> {
    match name {
        TSTypeName::IdentifierReference(name) => Some(name.name.to_string()),
        TSTypeName::QualifiedName(name) => Some(format!(
            "{}.{}",
            type_name_path(&name.left)?,
            name.right.name
        )),
        TSTypeName::ThisExpression(_) => None,
    }
}

/// Whether `argument` mentions one of `params` without being it.
fn nests_param(argument: &TSType<'_>, params: &[String]) -> bool {
    /// Finds a mention of a parameter.
    struct Mentions<'p> {
        /// The parameters looked for.
        params: &'p [String],
        /// Whether one was found.
        found: bool,
    }
    impl<'a> Visit<'a> for Mentions<'_> {
        fn visit_ts_type_reference(&mut self, reference: &TSTypeReference<'a>) {
            self.found |= type_name_path(&reference.type_name)
                .is_some_and(|path| self.params.contains(&path));
            walk::walk_ts_type_reference(self, reference);
        }
    }
    if let TSType::TSTypeReference(reference) = argument
        && type_name_path(&reference.type_name).is_some_and(|path| params.contains(&path))
    {
        return false;
    }
    let mut mentions = Mentions {
        params,
        found: false,
    };
    mentions.visit_ts_type(argument);
    mentions.found
}

/// An object type written in place that lies on the cycle of a recursive alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecursiveLiteral {
    /// The alias that declares it, and which of the module's aliases of that
    /// name it is (two functions may each declare one).
    pub(crate) alias: (String, usize),
    /// Its place inside the alias ([`LiteralPlace::path`]).
    pub(crate) path: String,
    /// The type parameters of that alias, in declaration order.
    pub(crate) params: Vec<String>,
}

/// The recursive aliases of a crate.
#[derive(Debug, Default)]
pub(crate) struct RecursiveAliases {
    /// Where each recursive alias of a module is declared.
    declarations: HashMap<ModuleKey, BTreeSet<u32>>,
    /// The object types on a cycle, by module and where they start.
    literals: HashMap<ModuleKey, HashMap<u32, RecursiveLiteral>>,
}

impl RecursiveAliases {
    /// The recursions among the aliases of `modules`. `imported` answers which
    /// declaration an imported name of a module names.
    pub(crate) fn find<'a>(
        modules: impl IntoIterator<Item = (&'a ModuleKey, &'a [AliasDeclaration])>,
        imported: impl Fn(&ModuleKey, &str) -> Option<(ModuleKey, String)>,
    ) -> Self {
        let nodes: Vec<(&ModuleKey, &AliasDeclaration)> = modules
            .into_iter()
            .flat_map(|(module, aliases)| aliases.iter().map(move |alias| (module, alias)))
            .collect();
        let mut named: HashMap<(&ModuleKey, &str), Vec<usize>> = HashMap::new();
        for (index, (module, alias)) in nodes.iter().enumerate() {
            named
                .entry((module, alias.name.as_str()))
                .or_default()
                .push(index);
        }
        let targets = |index: usize, reference: &Reference| -> Vec<usize> {
            let Some((module, alias)) = nodes.get(index) else {
                return Vec::new();
            };
            if reference.path == alias.name {
                return vec![index];
            }
            if let Some(local) = named.get(&(*module, reference.path.as_str())) {
                return local.clone();
            }
            imported(module, &reference.path)
                .and_then(|(declaring, name)| named.get(&(&declaring, name.as_str())).cloned())
                .unwrap_or_default()
        };
        // An alias that is an interface ends every path through it.
        let edges: Vec<Vec<(usize, &Reference)>> = nodes
            .iter()
            .enumerate()
            .map(|(index, (_, alias))| {
                if alias.is_interface {
                    return Vec::new();
                }
                alias
                    .references
                    .iter()
                    .flat_map(|reference| {
                        targets(index, reference)
                            .into_iter()
                            .map(move |target| (target, reference))
                    })
                    .collect()
            })
            .collect();
        let graph = &edges;
        let component = &components(graph);
        // The references of an alias to aliases of its own component.
        let inside = move |index: usize| {
            let own = component.get(index);
            graph
                .get(index)
                .into_iter()
                .flatten()
                .filter(move |(target, _)| component.get(*target) == own)
        };
        let growing: HashSet<usize> = (0..nodes.len())
            .filter(|index| inside(*index).any(|(_, reference)| reference.grows))
            .filter_map(|index| component.get(index).copied())
            .collect();
        let mut found = Self::default();
        for (index, (module, alias)) in nodes.iter().enumerate() {
            if component
                .get(index)
                .is_some_and(|own| growing.contains(own))
                || inside(index).next().is_none()
            {
                continue;
            }
            found
                .declarations
                .entry((*module).clone())
                .or_default()
                .insert(alias.start);
            let same_name = named
                .get(&(*module, alias.name.as_str()))
                .and_then(|same| same.iter().position(|declared| *declared == index))
                .unwrap_or_default();
            for place in &alias.literals {
                if inside(index)
                    .any(|(_, reference)| (place.start..place.end).contains(&reference.start))
                {
                    found.literals.entry((*module).clone()).or_default().insert(
                        place.start,
                        RecursiveLiteral {
                            alias: (alias.name.clone(), same_name),
                            path: place.path.clone(),
                            params: alias.params.clone(),
                        },
                    );
                }
            }
        }
        found
    }

    /// The object types of `module` that lie on a cycle, by where they start.
    pub(crate) fn literals_of(&self, module: &ModuleKey) -> HashMap<u32, RecursiveLiteral> {
        self.literals.get(module).cloned().unwrap_or_default()
    }

    /// Whether the alias `module` declares within `span`, its modifiers
    /// included, is recursive.
    pub(crate) fn declares(&self, module: &ModuleKey, span: Range<u32>) -> bool {
        self.declarations
            .get(module)
            .is_some_and(|starts| starts.range(span).next().is_some())
    }
}

/// The strongly connected component of each node of a graph (Tarjan's
/// algorithm, with its own stack so that a long chain of aliases is no
/// recursion of the compiler's).
fn components<T>(edges: &[Vec<(usize, T)>]) -> Vec<usize> {
    /// What the walk knows of one node.
    #[derive(Clone, Copy, Default)]
    struct Visit {
        /// The order it was reached in, from 1; 0 before.
        order: usize,
        /// The earliest node on the stack it reaches.
        low: usize,
        /// The next edge to follow.
        next: usize,
        /// Its component, once closed.
        component: Option<usize>,
    }
    let mut visits = vec![Visit::default(); edges.len()];
    let mut reached = 0_usize;
    let mut closed = 0_usize;
    let mut open: Vec<usize> = Vec::new();
    for root in 0..edges.len() {
        let mut path = vec![root];
        while let Some(&node) = path.last() {
            let Some(mut visit) = visits.get(node).copied() else {
                break;
            };
            if visit.component.is_some() {
                path.pop();
                continue;
            }
            if visit.order == 0 {
                reached = reached.saturating_add(1);
                visit.order = reached;
                visit.low = reached;
                open.push(node);
            }
            let edge = edges.get(node).and_then(|out| out.get(visit.next));
            visit.next = visit.next.saturating_add(1);
            if let Some((target, _)) = edge {
                match visits.get(*target) {
                    Some(seen) if seen.component.is_some() => {}
                    Some(seen) if seen.order != 0 => visit.low = visit.low.min(seen.order),
                    _ => path.push(*target),
                }
                if let Some(slot) = visits.get_mut(node) {
                    *slot = visit;
                }
                continue;
            }
            if let Some(slot) = visits.get_mut(node) {
                *slot = visit;
            }
            path.pop();
            if visit.low == visit.order {
                while let Some(member) = open.pop() {
                    if let Some(slot) = visits.get_mut(member) {
                        slot.component = Some(closed);
                    }
                    if member == node {
                        break;
                    }
                }
                closed = closed.saturating_add(1);
            }
            if let Some(parent) = path.last().and_then(|parent| visits.get_mut(*parent)) {
                parent.low = parent.low.min(visit.low);
            }
        }
    }
    visits
        .into_iter()
        .map(|visit| visit.component.unwrap_or(usize::MAX))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::components;

    /// Edges without data.
    fn graph(edges: &[&[usize]]) -> Vec<Vec<(usize, ())>> {
        edges
            .iter()
            .map(|out| out.iter().map(|target| (*target, ())).collect())
            .collect()
    }

    /// Whether the components of `edges` are the groups of nodes `expected`.
    fn components_are(edges: &[&[usize]], expected: &[&[usize]]) -> bool {
        let found = components(&graph(edges));
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (node, component) in found.into_iter().enumerate() {
            groups.entry(component).or_default().push(node);
        }
        groups.into_values().collect::<BTreeSet<_>>()
            == expected.iter().map(|group| group.to_vec()).collect()
    }

    #[test]
    fn nodes_of_one_cycle_share_a_component() {
        assert!(components_are(
            &[&[1], &[2], &[0, 3], &[3], &[0]],
            &[&[0, 1, 2], &[3], &[4]],
        ));
    }

    #[test]
    fn two_cycles_through_one_node_are_one_component() {
        assert!(components_are(
            &[&[1, 2], &[0], &[3], &[0]],
            &[&[0, 1, 2, 3]],
        ));
    }

    #[test]
    fn a_long_chain_does_not_exhaust_the_stack() {
        const LENGTH: usize = 200_000;
        let mut edges: Vec<Vec<(usize, ())>> = (1..=LENGTH).map(|next| vec![(next, ())]).collect();
        edges.push(Vec::new());
        let distinct: BTreeSet<usize> = components(&edges).into_iter().collect();
        assert_eq!(distinct.len(), LENGTH + 1);
    }
}
