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
//! (`type L = { next: L | null }`) ends every path to it, as an `interface`
//! does: its struct has its declaration's name.
//!
//! An intersection of records is a struct too, and it repeats the properties of
//! its members (`lowering::ty::annotations::record_intersections`): in
//! `interface Rest { next: (Left & Rest) | null }` the struct of `Left & Rest`
//! has a field of the type `Left & Rest`. So each declaration is two nodes of
//! the graph, what its name lowers to and what an intersection copies out of it
//! ([`View`]), and an intersection on a cycle is named by its declaration as an
//! object type is.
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
    Program, PropertyKey, TSArrayType, TSFunctionType, TSInterfaceDeclaration, TSIntersectionType,
    TSMethodSignature, TSPropertySignature, TSSignature, TSTupleType, TSType,
    TSTypeAliasDeclaration, TSTypeLiteral, TSTypeName, TSTypeParameterDeclaration,
    TSTypeParameterInstantiation, TSTypeReference, TSUnionType,
};
use oxc::ast_visit::{Visit, walk};
use oxc::span::Span;

use crate::context::ModuleKey;

/// One type alias or interface a module declares, at any depth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeDeclaration {
    /// The name it is declared by.
    name: String,
    /// Where the declaration starts in the source.
    start: u32,
    /// Its type parameters, in declaration order.
    params: Vec<String>,
    /// The types its right-hand side names.
    references: Vec<Reference>,
    /// The object types and intersections of its right-hand side.
    literals: Vec<LiteralPlace>,
    /// Whether it lowers to an interface: it is one, or it declares a plain
    /// object type.
    is_interface: bool,
}

/// Where an object type or an intersection stands in the right-hand side of an
/// alias.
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
    /// What the declaration takes from the type it names.
    position: Position,
}

/// What a declaration takes from a type it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    /// The type itself: the declaration is this type, or one of its arms is.
    Whole,
    /// Its properties: it is a member of an intersection, or extended.
    Members,
    /// Its name: it is the type of a property, an element, a parameter.
    Named,
}

/// One of the two nodes a declaration is in the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    /// What a reference to the declaration lowers to.
    Type,
    /// The properties an intersection copies out of it.
    Members,
}

impl View {
    /// Both.
    const ALL: [Self; 2] = [Self::Type, Self::Members];

    /// The node of this view of the declaration `index`.
    const fn node(self, index: usize) -> usize {
        let first = index.saturating_mul(2);
        match self {
            Self::Type => first,
            Self::Members => first.saturating_add(1),
        }
    }

    /// The view of a type that a reference at `position` needs, when this view
    /// of the declaration holding the reference is asked for.
    const fn followed(self, position: Position) -> Self {
        match (self, position) {
            (_, Position::Members) => Self::Members,
            (view, Position::Whole) => view,
            (_, Position::Named) => Self::Type,
        }
    }
}

impl TypeDeclaration {
    /// Every type alias and interface `program` declares.
    pub(crate) fn collect(program: &Program<'_>) -> Vec<Self> {
        let mut collector = Collector::default();
        collector.visit_program(program);
        collector.declarations
    }
}

/// Collects the aliases and interfaces of a module.
#[derive(Default)]
struct Collector {
    /// The declarations found.
    declarations: Vec<TypeDeclaration>,
}

impl<'a> Visit<'a> for Collector {
    fn visit_ts_type_alias_declaration(&mut self, alias: &TSTypeAliasDeclaration<'a>) {
        let mut body = DeclarationBody::new(alias.type_parameters.as_deref(), Position::Whole);
        body.visit_ts_type(&alias.type_annotation);
        let is_interface = is_plain_object_type(&alias.type_annotation);
        self.declarations
            .push(body.declaration(&alias.id.name, alias.span.start, is_interface));
    }

    fn visit_ts_interface_declaration(&mut self, interface: &TSInterfaceDeclaration<'a>) {
        let mut body =
            DeclarationBody::new(interface.type_parameters.as_deref(), Position::Members);
        for heritage in &interface.extends {
            body.name(
                &heritage.type_name,
                heritage.type_arguments.as_deref(),
                heritage.span.start,
            );
        }
        body.position = Position::Named;
        for heritage in &interface.extends {
            if let Some(arguments) = &heritage.type_arguments {
                body.visit_ts_type_parameter_instantiation(arguments);
            }
        }
        body.visit_ts_interface_body(&interface.body);
        self.declarations
            .push(body.declaration(&interface.id.name, interface.span.start, true));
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

/// What the right-hand side of one alias, or the body of one interface, names.
struct DeclarationBody {
    /// The declaration's type parameters.
    params: Vec<String>,
    /// The type names found.
    references: Vec<Reference>,
    /// The object types and intersections found.
    literals: Vec<LiteralPlace>,
    /// The steps to the type being visited ([`LiteralPlace::path`]).
    path: String,
    /// What the declaration takes from the type being visited.
    position: Position,
}

impl DeclarationBody {
    /// Nothing read yet of a declaration with `params`, whose first type is at
    /// `position`.
    fn new(params: Option<&TSTypeParameterDeclaration<'_>>, position: Position) -> Self {
        Self {
            params: params
                .into_iter()
                .flat_map(|params| &params.params)
                .map(|param| param.name.name.to_string())
                .collect(),
            references: Vec::new(),
            literals: Vec::new(),
            path: String::new(),
            position,
        }
    }

    /// The declaration `name` that starts at `start` and has this body.
    fn declaration(self, name: &str, start: u32, is_interface: bool) -> TypeDeclaration {
        TypeDeclaration {
            name: name.to_owned(),
            start,
            params: self.params,
            references: self.references,
            literals: self.literals,
            is_interface,
        }
    }

    /// Visit what stands at `position`.
    fn at(&mut self, position: Position, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.position, position);
        visit(self);
        self.position = outer;
    }

    /// Record the type `span` as a place, and visit what is in it. Steps no
    /// name or number tells apart (the branches of a conditional type) end in
    /// how many came before.
    fn place(&mut self, span: Span, visit: impl FnOnce(&mut Self)) {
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
                start: span.start,
                end: span.end,
                path: body.path.clone(),
            });
            visit(body);
        });
    }

    /// Record a mention of the type `name` with `arguments`.
    fn name(
        &mut self,
        name: &TSTypeName<'_>,
        arguments: Option<&TSTypeParameterInstantiation<'_>>,
        start: u32,
    ) {
        if let Some(path) = type_name_path(name)
            && !self.params.contains(&path)
        {
            let grows = arguments.is_some_and(|arguments| {
                arguments
                    .params
                    .iter()
                    .any(|argument| nests_param(argument, &self.params))
            });
            self.references.push(Reference {
                path,
                start,
                grows,
                position: self.position,
            });
        }
    }

    /// Visit what is one step further in.
    fn step(&mut self, step: &str, visit: impl FnOnce(&mut Self)) {
        let outer = self.path.len();
        self.path.push_str(step);
        visit(self);
        self.path.truncate(outer);
    }
}

impl<'a> Visit<'a> for DeclarationBody {
    fn visit_ts_type_literal(&mut self, literal: &TSTypeLiteral<'a>) {
        self.place(literal.span, |body| {
            body.at(Position::Named, |body| {
                walk::walk_ts_type_literal(body, literal);
            });
        });
    }

    fn visit_ts_union_type(&mut self, union: &TSUnionType<'a>) {
        for (index, arm) in union.types.iter().enumerate() {
            self.step(&format!("|{index}"), |body| body.visit_ts_type(arm));
        }
    }

    fn visit_ts_intersection_type(&mut self, intersection: &TSIntersectionType<'a>) {
        self.place(intersection.span, |body| {
            body.at(Position::Members, |body| {
                for (index, part) in intersection.types.iter().enumerate() {
                    body.step(&format!("&{index}"), |body| body.visit_ts_type(part));
                }
            });
        });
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
        self.at(Position::Named, |tuple_body| {
            for (index, element) in tuple.element_types.iter().enumerate() {
                tuple_body.step(&format!("[{index}"), |body| {
                    body.visit_ts_tuple_element(element);
                });
            }
        });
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
        self.name(
            &reference.type_name,
            reference.type_arguments.as_deref(),
            reference.span.start,
        );
        walk::walk_ts_type_reference(self, reference);
    }

    fn visit_ts_array_type(&mut self, array: &TSArrayType<'a>) {
        self.at(Position::Named, |body| {
            walk::walk_ts_array_type(body, array);
        });
    }

    fn visit_ts_function_type(&mut self, function: &TSFunctionType<'a>) {
        self.at(Position::Named, |body| {
            walk::walk_ts_function_type(body, function);
        });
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

/// An object type or intersection written in place that lies on the cycle of a
/// recursive alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecursiveLiteral {
    /// The alias or interface that declares it, and which of the module's aliases of that
    /// name it is (two functions may each declare one).
    pub(crate) alias: (String, usize),
    /// Its place inside the alias ([`LiteralPlace::path`]).
    pub(crate) path: String,
    /// The type parameters of that alias, in declaration order.
    pub(crate) params: Vec<String>,
}

/// How the type declarations of a crate depend on each other.
#[derive(Debug, Default)]
struct Dependencies {
    /// The module of each declaration, and where it starts. Its two nodes are
    /// [`View::node`]'s.
    declarations: Vec<(ModuleKey, u32)>,
    /// The nodes each node needs lowered to be right.
    needs: Vec<Vec<usize>>,
    /// The component of each node; a component needs only itself and those
    /// numbered below it.
    components: Vec<usize>,
}

impl Dependencies {
    /// How many times the declarations of each module have to be lowered, in a
    /// fixed order, for each to be lowered after everything it needs.
    /// `is_later` says whether that order has the second declaration after the
    /// first.
    ///
    /// Repeating them until none changes would not end: a recursion through a
    /// growing type argument is another type each time.
    fn rounds(
        &self,
        is_later: impl Fn(&(ModuleKey, u32), &(ModuleKey, u32)) -> bool,
    ) -> HashMap<ModuleKey, usize> {
        let mut order: Vec<usize> = (0..self.needs.len()).collect();
        order.sort_by_key(|node| self.components.get(*node));
        let declaration = |node: usize| self.declarations.get(node / 2);
        let mut settled: HashMap<usize, usize> = HashMap::new();
        for group in order.chunk_by(|a, b| self.components.get(*a) == self.components.get(*b)) {
            let Some(own) = group
                .first()
                .and_then(|node| self.components.get(*node).copied())
            else {
                continue;
            };
            let mut rounds = 1_usize;
            let mut is_cyclic = false;
            for node in group {
                for target in self.needs.get(*node).into_iter().flatten() {
                    let component = self.components.get(*target).copied().unwrap_or_default();
                    if component == own {
                        is_cyclic |= declaration(*node)
                            .zip(declaration(*target))
                            .is_some_and(|(from, to)| from == to || is_later(from, to));
                        continue;
                    }
                    let waits = declaration(*node)
                        .zip(declaration(*target))
                        .is_some_and(|(from, to)| is_later(from, to));
                    let needed = settled.get(&component).copied().unwrap_or(1);
                    rounds = rounds.max(needed.saturating_add(usize::from(waits)));
                }
            }
            settled.insert(own, rounds.saturating_add(usize::from(is_cyclic)));
        }
        let mut of_modules: HashMap<ModuleKey, usize> = HashMap::new();
        for (node, component) in self.components.iter().enumerate() {
            if let Some((module, _)) = declaration(node) {
                let rounds = of_modules.entry(module.clone()).or_default();
                *rounds = (*rounds).max(settled.get(component).copied().unwrap_or(1));
            }
        }
        of_modules
    }
}

/// The recursive aliases of a crate.
#[derive(Debug, Default)]
pub(crate) struct RecursiveAliases {
    /// Which declaration needs which.
    dependencies: Dependencies,
    /// How many times the declarations of a module are lowered, in source
    /// order, for each to see what it needs of the others.
    rounds: HashMap<ModuleKey, usize>,
    /// Where each recursive alias of a module is declared.
    declarations: HashMap<ModuleKey, BTreeSet<u32>>,
    /// The object types and intersections on a cycle, by module and where they
    /// start and end.
    literals: HashMap<ModuleKey, HashMap<(u32, u32), RecursiveLiteral>>,
}

impl RecursiveAliases {
    /// The recursions among the aliases of `modules`. `imported` answers which
    /// declaration an imported name of a module names.
    pub(crate) fn find<'a>(
        modules: impl IntoIterator<Item = (&'a ModuleKey, &'a [TypeDeclaration])>,
        imported: impl Fn(&ModuleKey, &str) -> Option<(ModuleKey, String)>,
    ) -> Self {
        let nodes: Vec<(&ModuleKey, &TypeDeclaration)> = modules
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
        // The name of an interface ends every path to it.
        let mut edges: Vec<Vec<(usize, &Reference)>> = Vec::with_capacity(nodes.len());
        for (index, (_, declared)) in nodes.iter().enumerate() {
            for view in View::ALL {
                if declared.is_interface && view == View::Type {
                    edges.push(Vec::new());
                    continue;
                }
                let references = declared.references.iter().flat_map(|reference| {
                    let followed = view.followed(reference.position);
                    targets(index, reference)
                        .into_iter()
                        .map(move |target| (followed.node(target), reference))
                });
                edges.push(references.collect());
            }
        }
        let graph = &edges;
        let component = &components(graph);
        // The references of a node to nodes of its own component.
        let inside_node = move |node: usize| {
            let own = component.get(node);
            graph
                .get(node)
                .into_iter()
                .flatten()
                .filter(move |(target, _)| component.get(*target) == own)
        };
        let growing: HashSet<usize> = (0..graph.len())
            .filter(|node| inside_node(*node).any(|(_, reference)| reference.grows))
            .filter_map(|node| component.get(node).copied())
            .collect();
        // The references of a declaration that lie on a cycle, in either view.
        let growing = &growing;
        let inside = move |index: usize| {
            View::ALL
                .into_iter()
                .map(move |view| view.node(index))
                .filter(move |node| {
                    component
                        .get(*node)
                        .is_some_and(|own| !growing.contains(own))
                })
                .flat_map(inside_node)
        };
        let mut found = Self::default();
        for (index, (module, alias)) in nodes.iter().enumerate() {
            if inside(index).next().is_none() {
                continue;
            }
            if !alias.is_interface {
                found
                    .declarations
                    .entry((*module).clone())
                    .or_default()
                    .insert(alias.start);
            }
            let same_name = named
                .get(&(*module, alias.name.as_str()))
                .and_then(|same| same.iter().position(|declared| *declared == index))
                .unwrap_or_default();
            for place in &alias.literals {
                if inside(index)
                    .any(|(_, reference)| (place.start..place.end).contains(&reference.start))
                {
                    found.literals.entry((*module).clone()).or_default().insert(
                        (place.start, place.end),
                        RecursiveLiteral {
                            alias: (alias.name.clone(), same_name),
                            path: place.path.clone(),
                            params: alias.params.clone(),
                        },
                    );
                }
            }
        }
        found.dependencies = Dependencies {
            declarations: nodes
                .iter()
                .map(|(module, declared)| ((*module).clone(), declared.start))
                .collect(),
            needs: edges
                .iter()
                .map(|out| out.iter().map(|(target, _)| *target).collect())
                .collect(),
            components: component.clone(),
        };
        found.rounds = found
            .dependencies
            .rounds(|(from, start), (to, target)| from == to && target > start);
        found
    }

    /// How many times the declarations of `module` are lowered, in source order,
    /// for each to see the declarations of the module it needs.
    pub(crate) fn rounds_in(&self, module: &ModuleKey) -> usize {
        self.rounds.get(module).copied().unwrap_or(1)
    }

    /// How many times each module of `order` is predeclared, in that order, for
    /// its declarations to see those of other modules they need.
    pub(crate) fn rounds_of(&self, order: &[ModuleKey]) -> Vec<usize> {
        let position: HashMap<&ModuleKey, usize> = order
            .iter()
            .enumerate()
            .map(|(index, module)| (module, index))
            .collect();
        let rounds = self
            .dependencies
            .rounds(|(from, _), (to, _)| position.get(to) > position.get(from));
        order
            .iter()
            .map(|module| rounds.get(module).copied().unwrap_or(1))
            .collect()
    }

    /// The object types and intersections of `module` that lie on a cycle, by
    /// where they start and end.
    pub(crate) fn literals_of(&self, module: &ModuleKey) -> HashMap<(u32, u32), RecursiveLiteral> {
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
