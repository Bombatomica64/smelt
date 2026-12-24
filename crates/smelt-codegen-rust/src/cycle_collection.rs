//! Which generated types the cycle collector traces (`docs/design/memory.md` §6).
//!
//! The runtime collector (`smelt-runtime/src/runtime/cycle_collector.rs`) frees
//! the reference cycles `Rc` counting cannot, over the program's own `Rc`
//! allocations. It only sees the edges a value reports through `SmeltCcTrace`,
//! and a cycle is only collected when one of its values is a candidate root.
//! This module decides, from the program's types alone, which values those are,
//! so a program whose types cannot form a cycle emits exactly what it did
//! before.
//!
//! # The type graph
//!
//! A node is a type the emitter knows the storage of, and an edge says "a value
//! of this type can own a value of that type":
//!
//! * `T | undefined` owns a `T`; a list `E[]` owns its `E`s; a `Map<K, V>` its
//!   keys and values;
//! * a reference record or class (`Name(Rc<RefCell<NameInner>>)`) owns its
//!   fields;
//! * a function value owns its closure's captures. Which closure a function
//!   value holds is not known statically, so every function type is one node
//!   whose edges are the captures of every closure the program creates that
//!   escapes its frame (one that does not is never held by a heap value). A
//!   capture of a binding that changes after the closure is made (a mutable
//!   `let`, a `const` arrow that names itself) is held through a shared cell,
//!   its own node;
//! * an erased value (`unknown`) owns erased values, when the program writes a
//!   property of an erased object.
//!
//! Every other type (a primitive, a union, a tuple, a `Record`, a `Set`, a view
//! or polymorphic handle, a generic parameter) has no edges: what it holds is
//! not traced, which the collector reads as an outside reference, so it only
//! ever keeps values alive.
//!
//! # Early and late references
//!
//! A reference made while nothing points to its owner yet, such as a field a
//! constructor stores, leads to an older value: it is *early*. References that
//! are all early form no cycle, so a type is on a cycle of values only when a
//! *late* edge stays inside its strongly connected component. `Cycle` in
//! `proofs/` proves both, and [`traced_components`] is the check it proves; the shared
//! cases are `proofs/cases/cycles.json`.
//!
//! The elements of a list or a map, the content of a shared cell and the
//! properties of an erased object are late. A record's field is late when the
//! program can write it after something points to the record ([`late_writes`]).
//! Everything else is early: the value inside a `T | undefined`, a closure's
//! captures, a field only constructors store. In a component with a late edge:
//!
//! * a reference record is a **root**: its handle's `Drop`
//!   releases a candidate (`smelt_cc_release`). Only non-generic records: a
//!   `Drop` impl cannot carry the `'static` bound the collector needs, and Rust
//!   refuses a `Drop` with bounds its struct does not have;
//! * a type that reaches such a cycle is **traced**: a record field of that
//!   type reports its edges, and a closure capturing a value of that type is
//!   registered with the collector when it is created.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan is shared with the emitter and the reference storage modules"
)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

use smelt_hir::{CaptureMode, Symbol, Type, TypeId};
use smelt_mir::{BasicBlock, LocalId, Mir, MirClosure, Operand, Place, Rvalue, Statement};

use crate::classes::{effective_class_fields, effective_interface_fields, find_class};
use crate::emitter::weak_receiver::WeakReceiverPlan;

mod late_writes;

use late_writes::LateWrites;

/// A node of the type graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Node {
    /// A type by its interned id.
    Ty(TypeId),
    /// A reference record or class, by name.
    Record(Symbol),
    /// Every function value.
    Function,
    /// A shared cell holding a captured binding of this type.
    Cell(TypeId),
    /// Every erased value.
    Erased,
}

impl Node {
    /// The record this node names, if it is one.
    const fn record(self) -> Option<Symbol> {
        match self {
            Self::Record(name) => Some(name),
            Self::Ty(_) | Self::Function | Self::Cell(_) | Self::Erased => None,
        }
    }
}

/// One reference a value can own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edge {
    /// What it leads to.
    to: Node,
    /// Whether it can be made after something points to its owner.
    late: bool,
}

impl Edge {
    /// A reference every owner has from the moment it is made.
    const fn early(to: Node) -> Self {
        Self { to, late: false }
    }

    /// A reference an owner can get at any time.
    const fn late(to: Node) -> Self {
        Self { to, late: true }
    }
}

/// The cycle collector's plan for one program.
#[derive(Debug, Default)]
pub(crate) struct CyclePlan {
    /// Reference records whose handle releases a candidate root on `Drop`.
    roots: HashSet<Symbol>,
    /// Reference records that report their edges (`impl SmeltCcTrace`).
    traced_records: HashSet<Symbol>,
    /// Types whose values report edges, and whose rendering every runtime
    /// `SmeltCcTrace` impl covers.
    traced_types: HashSet<TypeId>,
    /// Erased objects and arrays release candidate roots on `Drop`.
    erased_cycles: bool,
}

impl CyclePlan {
    /// The plan of `mir`. `handles` are the reference records whose storage is a
    /// plain `Name(Rc<RefCell<NameInner>>)` handle; any other storage is opaque.
    /// A capture `weak` makes weak (W1, `docs/design/memory.md` §2) owns nothing.
    pub(crate) fn plan(
        mir: &Mir,
        handles: &HashSet<Symbol>,
        weak: &WeakReceiverPlan,
        needs_unknown: bool,
    ) -> Self {
        let graph = TypeGraph::build(mir, handles, weak, needs_unknown);
        let cyclic = graph.cyclic_mutable_nodes(mir);
        if cyclic.is_empty() {
            return Self::default();
        }
        let reaching = graph.reaching(&cyclic);
        let roots = cyclic
            .iter()
            .filter_map(|node| node.record())
            .filter(|name| !is_generic(mir, *name))
            .collect();
        let traced_records = reaching.iter().filter_map(|node| node.record()).collect();
        let mut plan = Self {
            roots,
            traced_records,
            traced_types: HashSet::new(),
            erased_cycles: cyclic.contains(&Node::Erased),
        };
        for node in &reaching {
            if let Node::Ty(ty) | Node::Cell(ty) = node
                && supported(mir, *ty, &reaching, handles, &mut HashSet::new())
            {
                plan.traced_types.insert(*ty);
            }
        }
        plan
    }

    /// Whether the program carries the collector at all.
    pub(crate) fn is_enabled(&self) -> bool {
        !self.traced_types.is_empty() || !self.traced_records.is_empty() || self.erased_cycles
    }

    /// Whether erased objects and arrays are candidate roots.
    pub(crate) const fn erased_cycles(&self) -> bool {
        self.erased_cycles
    }

    /// Whether `name`'s handle releases a candidate root when dropped.
    pub(crate) fn is_root(&self, name: Symbol) -> bool {
        self.roots.contains(&name)
    }

    /// Whether `name` implements `SmeltCcTrace`.
    pub(crate) fn is_traced_record(&self, name: Symbol) -> bool {
        self.traced_records.contains(&name)
    }

    /// Whether a value of type `ty` reports edges: a record field of this type
    /// is traced, and a closure capturing one is registered.
    pub(crate) fn traces(&self, ty: TypeId) -> bool {
        self.traced_types.contains(&ty)
    }
}

/// Whether the record `name` declares type parameters.
fn is_generic(mir: &Mir, name: Symbol) -> bool {
    find_class(mir, name).map_or_else(
        || {
            mir.interfaces
                .iter()
                .find(|interface| interface.name == name)
                .is_some_and(|interface| !interface.type_params.is_empty())
        },
        |class| !class.type_params.is_empty(),
    )
}

/// The references a record `name` holds: one for each declared field, late when
/// the program can write that field late.
fn record_field_edges(mir: &Mir, name: Symbol, late: &LateWrites) -> Vec<Edge> {
    find_class(mir, name)
        .map(|class| effective_class_fields(mir, class))
        .or_else(|| {
            mir.interfaces
                .iter()
                .find(|interface| interface.name == name)
                .map(|interface| effective_interface_fields(mir, interface))
        })
        .unwrap_or_default()
        .iter()
        .map(|field| Edge {
            to: Node::Ty(field.ty),
            late: late.reaches(mir, field.name),
        })
        .collect()
}

/// Whether every runtime `SmeltCcTrace` impl a value of `ty` needs exists: a
/// traced type is spelled with the constructors the runtime traces, and its
/// untraced parts are primitives the runtime implements as leaves.
fn supported(
    mir: &Mir,
    ty: TypeId,
    reaching: &HashSet<Node>,
    handles: &HashSet<Symbol>,
    seen: &mut HashSet<TypeId>,
) -> bool {
    if !seen.insert(ty) {
        return true;
    }
    let traced = |part: TypeId| reaching.contains(&Node::Ty(part));
    match mir.types.get(ty) {
        Some(Type::Optional(inner, _) | Type::List(inner)) => {
            traced(*inner) && supported(mir, *inner, reaching, handles, seen)
        }
        Some(Type::JsMap(key, value)) => [*key, *value].into_iter().all(|part| {
            if traced(part) {
                supported(mir, part, reaching, handles, seen)
            } else {
                is_leaf(mir, part)
            }
        }),
        Some(Type::Class { name, .. }) => {
            handles.contains(name) && reaching.contains(&Node::Record(*name))
        }
        // Any closure handle (`Rc<dyn Fn ..>`, the runtime's blanket impl) or
        // erased-rest callable (`SmeltErasedFunction`).
        Some(Type::Function(_)) => true,
        Some(Type::Unknown) => true,
        _ => false,
    }
}

/// Whether the runtime implements `SmeltCcTrace` for `ty` as a leaf with no
/// edges.
fn is_leaf(mir: &Mir, ty: TypeId) -> bool {
    matches!(
        mir.types.get(ty),
        Some(Type::Bool | Type::Float | Type::Int | Type::String | Type::None(_))
    )
}

/// The type graph of one program.
struct TypeGraph {
    /// Every node reachable from a record or a capture, in discovery order.
    nodes: Vec<Node>,
    /// Each node's successors: the nodes a value there can own directly.
    edges: HashMap<Node, Vec<Edge>>,
}

impl TypeGraph {
    /// Build the graph of `mir`.
    fn build(
        mir: &Mir,
        handles: &HashSet<Symbol>,
        weak: &WeakReceiverPlan,
        needs_unknown: bool,
    ) -> Self {
        let mut captures = Vec::new();
        // What the program stores into erased objects after they exist: an
        // erased object owns a value of each of these types.
        let mut erased_writes = Vec::new();
        let bodies = mir
            .functions
            .iter()
            .map(|function| (&function.blocks, &function.locals, Some(function)))
            .chain(
                mir.closures
                    .iter()
                    .map(|closure| (&closure.blocks, &closure.locals, None)),
            );
        for (blocks, locals, function) in bodies {
            let local_ty = |local: LocalId| {
                usize::try_from(local.0)
                    .ok()
                    .and_then(|index| locals.get(index))
                    .map(|decl| decl.ty)
            };
            for (block_index, block) in blocks.iter().enumerate() {
                for (statement_index, statement) in block.statements.iter().enumerate() {
                    if let Statement::Assign {
                        dest,
                        value: Rvalue::Closure { id, .. },
                    } = statement
                        && let Some(closure) = usize::try_from(id.0)
                            .ok()
                            .and_then(|index| mir.closures.get(index))
                        // A closure only ever called in its frame is never held
                        // by a heap value, so it is on no cycle that outlives
                        // the frame (its self-reference is weak, W7).
                        && !stays_in_frame(mir, blocks, closure, *dest)
                    {
                        // A weak receiver capture is a back-edge, no cycle. A
                        // closure body is never a constructor, so a closure
                        // built there keeps every capture.
                        let weak_capture = |capture: &smelt_mir::MirClosureCapture| {
                            function.is_some_and(|creator| {
                                weak.captures_receiver_weakly(mir, creator, *id, capture)
                            })
                        };
                        for capture in closure
                            .captures
                            .iter()
                            .filter(|capture| !weak_capture(capture))
                        {
                            let through_cell = capture.mode == CaptureMode::ByMut
                                || written_after(
                                    blocks,
                                    (block_index, statement_index),
                                    capture.source_local,
                                );
                            captures.push(if through_cell {
                                Node::Cell(capture.ty)
                            } else {
                                Node::Ty(capture.ty)
                            });
                        }
                    }
                    if needs_unknown
                        && let Statement::AssignPlace { place, value } = statement
                        && let Place::Field { base, .. } | Place::Index { base, .. } = place
                        && local_ty(*base)
                            .is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::Unknown)))
                        && let Some(stored) = stored_node(mir, value, &local_ty)
                    {
                        erased_writes.push(stored);
                    }
                    // A typed value copied into an erased binding (a function
                    // bound into the cell its own body reads, compat `curry`'s
                    // `wrapper`) is owned by that erased value too.
                    if needs_unknown
                        && let Some((dest, source)) = erased_copy(statement)
                        && local_ty(dest)
                            .is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::Unknown)))
                        && let Some(ty) = local_ty(source)
                        && !matches!(mir.types.get(ty), Some(Type::Unknown))
                        && !is_leaf(mir, ty)
                    {
                        erased_writes.push(Node::Ty(ty));
                    }
                }
            }
        }
        let late = LateWrites::of(mir);
        let successors = |node: Node| -> Vec<Edge> {
            match node {
                Node::Ty(ty) => match mir.types.get(ty) {
                    Some(Type::Optional(inner, _)) => vec![Edge::early(Node::Ty(*inner))],
                    Some(Type::List(inner)) => vec![Edge::late(Node::Ty(*inner))],
                    Some(Type::JsMap(key, value)) => {
                        vec![Edge::late(Node::Ty(*key)), Edge::late(Node::Ty(*value))]
                    }
                    Some(Type::Class { name, .. }) if handles.contains(name) => {
                        vec![Edge::early(Node::Record(*name))]
                    }
                    Some(Type::Function(_)) => vec![Edge::early(Node::Function)],
                    Some(Type::Unknown) => vec![Edge::early(Node::Erased)],
                    _ => Vec::new(),
                },
                Node::Record(name) => record_field_edges(mir, name, &late),
                Node::Function => captures.iter().copied().map(Edge::early).collect(),
                Node::Cell(ty) => vec![Edge::late(Node::Ty(ty))],
                Node::Erased => erased_writes.iter().copied().map(Edge::late).collect(),
            }
        };
        let mut graph = Self {
            nodes: Vec::new(),
            edges: HashMap::new(),
        };
        let mut queue: VecDeque<Node> = handles
            .iter()
            .map(|name| Node::Record(*name))
            .chain(captures.iter().copied())
            .chain(erased_writes.first().map(|_| Node::Erased))
            .collect();
        while let Some(node) = queue.pop_front() {
            if graph.edges.contains_key(&node) {
                continue;
            }
            let next = successors(node);
            queue.extend(next.iter().map(|edge| edge.to));
            graph.edges.insert(node, next);
            graph.nodes.push(node);
        }
        graph
    }

    /// The direct successors of `node`.
    fn successors(&self, node: Node) -> &[Edge] {
        self.edges.get(&node).map_or(&[], Vec::as_slice)
    }

    /// The mutable nodes that can be on a cycle of values: those of every
    /// component that a late edge can stay inside.
    fn cyclic_mutable_nodes(&self, mir: &Mir) -> Vec<Node> {
        let components = self.components();
        let edges: Vec<TypeEdge> = self
            .nodes
            .iter()
            .flat_map(|node| {
                self.successors(*node)
                    .iter()
                    .map(move |edge| (*node, *edge))
            })
            .filter_map(|(from, edge)| {
                Some(TypeEdge {
                    from: *components.get(&from)?,
                    to: *components.get(&edge.to)?,
                    late: edge.late,
                })
            })
            .collect();
        let traced = traced_components(&edges);
        self.nodes
            .iter()
            .copied()
            .filter(|node| {
                is_mutable(mir, *node)
                    // An order that does not hold proves nothing: trace all.
                    && traced.as_ref().is_none_or(|numbers| {
                        components.get(node).is_none_or(|own| numbers.contains(own))
                    })
            })
            .collect()
    }

    /// The strongly connected component of each node (Tarjan, iteratively: a
    /// type graph can be deep), numbered so that no edge leads to a higher
    /// number: a component is finished after all it leads to.
    fn components(&self) -> HashMap<Node, usize> {
        let mut index_of: HashMap<Node, usize> = HashMap::new();
        let mut low: HashMap<Node, usize> = HashMap::new();
        let mut component_of: HashMap<Node, usize> = HashMap::new();
        let mut stack: Vec<Node> = Vec::new();
        let mut next_component = 0_usize;
        for root in &self.nodes {
            if index_of.contains_key(root) {
                continue;
            }
            // (node, next successor to visit)
            let mut frames: Vec<(Node, usize)> = vec![(*root, 0)];
            while let Some((node, position)) = frames.last().copied() {
                if position == 0 && !index_of.contains_key(&node) {
                    let index = index_of.len();
                    index_of.insert(node, index);
                    low.insert(node, index);
                    stack.push(node);
                }
                if let Some(next) = self.successors(node).get(position).map(|edge| edge.to) {
                    if let Some(frame) = frames.last_mut() {
                        frame.1 = frame.1.saturating_add(1);
                    }
                    if let Some(next_at) = index_of.get(&next).copied() {
                        // A visited node with no component yet is on the stack.
                        if !component_of.contains_key(&next) {
                            let lowest = lowest_of(&low, node).min(next_at);
                            low.insert(node, lowest);
                        }
                    } else {
                        frames.push((next, 0));
                    }
                    continue;
                }
                frames.pop();
                if let Some((parent, _)) = frames.last().copied() {
                    let lowest = lowest_of(&low, parent).min(lowest_of(&low, node));
                    low.insert(parent, lowest);
                }
                if low.get(&node) == index_of.get(&node) {
                    while let Some(member) = stack.pop() {
                        component_of.insert(member, next_component);
                        if member == node {
                            break;
                        }
                    }
                    next_component = next_component.saturating_add(1);
                }
            }
        }
        component_of
    }

    /// Every node that reaches one of `targets` (the targets included).
    fn reaching(&self, targets: &[Node]) -> HashSet<Node> {
        let mut predecessors: HashMap<Node, Vec<Node>> = HashMap::new();
        for node in &self.nodes {
            for next in self.successors(*node) {
                predecessors.entry(next.to).or_default().push(*node);
            }
        }
        let mut reaching: HashSet<Node> = targets.iter().copied().collect();
        let mut stack: Vec<Node> = targets.to_vec();
        while let Some(node) = stack.pop() {
            for previous in predecessors.get(&node).into_iter().flatten() {
                if reaching.insert(*previous) {
                    stack.push(*previous);
                }
            }
        }
        reaching
    }
}

/// One edge between the components of two types, as `Cycle` in `proofs/` has it.
#[derive(Debug, Clone, Copy)]
struct TypeEdge {
    /// The component of the owner's type.
    from: usize,
    /// The component of the type it leads to.
    to: usize,
    /// Whether it can be made after something points to its owner.
    late: bool,
}

/// The components whose types can be on a cycle of values, those a late edge
/// stays inside; `None` when the numbers are not in the order of the edges,
/// which leaves nothing proved (`collection` in `proofs/src/Cycle.antt`).
fn traced_components(edges: &[TypeEdge]) -> Option<HashSet<usize>> {
    edges.iter().all(|edge| edge.to <= edge.from).then(|| {
        edges
            .iter()
            .filter(|edge| edge.late && edge.from == edge.to)
            .map(|edge| edge.from)
            .collect()
    })
}

/// `node`'s low-link in Tarjan's walk (every visited node has one).
fn lowest_of(low: &HashMap<Node, usize>, node: Node) -> usize {
    low.get(&node).copied().unwrap_or(usize::MAX)
}

/// Whether a value at `node` can be written after it is created: a cycle of
/// values needs one such value.
fn is_mutable(mir: &Mir, node: Node) -> bool {
    match node {
        Node::Ty(ty) => matches!(mir.types.get(ty), Some(Type::List(_) | Type::JsMap(..))),
        Node::Record(_) | Node::Cell(_) | Node::Erased => true,
        Node::Function => false,
    }
}

/// Whether `local` may be written after the statement at `at`: by a later
/// statement of the same block, or in any block reachable from it.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "write classifier: the listed statements write the local; every other statement does not"
)]
fn written_after(blocks: &[BasicBlock], at: (usize, usize), local: LocalId) -> bool {
    let writes = |statement: &Statement| match statement {
        Statement::Assign { dest, .. } => *dest == local,
        Statement::AssignPlace {
            place: Place::Local(written),
            ..
        } => *written == local,
        _ => false,
    };
    let (block_index, statement_index) = at;
    let Some(block) = blocks.get(block_index) else {
        return true;
    };
    if block
        .statements
        .iter()
        .skip(statement_index.saturating_add(1))
        .any(writes)
    {
        return true;
    }
    let index_of = |id: smelt_mir::BlockId| blocks.iter().position(|candidate| candidate.id == id);
    let mut seen = HashSet::new();
    let mut stack: Vec<usize> = block
        .terminator
        .as_ref()
        .map_or_default(successor_blocks)
        .into_iter()
        .filter_map(index_of)
        .collect();
    while let Some(index) = stack.pop() {
        if !seen.insert(index) {
            continue;
        }
        let Some(next) = blocks.get(index) else {
            continue;
        };
        if next.statements.iter().any(writes) {
            return true;
        }
        stack.extend(
            next.terminator
                .as_ref()
                .map_or_default(successor_blocks)
                .into_iter()
                .filter_map(index_of),
        );
    }
    false
}

/// The blocks a terminator can continue to.
fn successor_blocks(terminator: &smelt_mir::Terminator) -> Vec<smelt_mir::BlockId> {
    crate::emitter::terminator_successors(terminator)
}

/// Whether the closure value defined into `dest` stays in `frame`
/// (`crate::closure_frame`): `dest`, other definitions of the same closure,
/// and every local a copy of one of them reaches may hold it.
fn stays_in_frame(mir: &Mir, frame: &[BasicBlock], closure: &MirClosure, dest: LocalId) -> bool {
    let mut names = crate::closure_frame::closure_holders(mir, frame, closure);
    names.push(dest);
    let mut grown = true;
    while grown {
        grown = false;
        for statement in frame.iter().flat_map(|block| &block.statements) {
            if let Statement::Assign {
                dest: copy,
                value:
                    Rvalue::Use(
                        Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
                    ),
            } = statement
                && names.contains(source)
                && !names.contains(copy)
            {
                names.push(*copy);
                grown = true;
            }
        }
    }
    crate::closure_frame::closure_stays_in_frame(mir, frame, closure, &|local| {
        names.contains(&local)
    })
}

/// The destination and source locals of a plain copy between locals.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only a plain local-to-local copy is matched; every other statement is not one"
)]
fn erased_copy(statement: &Statement) -> Option<(LocalId, LocalId)> {
    let (dest, value) = match statement {
        Statement::Assign { dest, value } => (*dest, value),
        Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        } => (*dest, value),
        _ => return None,
    };
    match value {
        Rvalue::Use(Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source))) => {
            Some((dest, *source))
        }
        _ => None,
    }
}

/// The node of the value `value` stores into an erased object, or `None` for
/// a primitive, which owns nothing. A plain copy of a local is its type; any
/// other value is assumed to be an erased object itself.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a plain copy has a known type; every other rvalue is assumed to be an erased object"
)]
fn stored_node(
    mir: &Mir,
    value: &Rvalue,
    local_ty: &dyn Fn(LocalId) -> Option<TypeId>,
) -> Option<Node> {
    match value {
        Rvalue::Use(operand) => match operand.local().and_then(local_ty) {
            Some(ty) if is_leaf(mir, ty) => None,
            Some(ty) => Some(Node::Ty(ty)),
            None => Some(Node::Erased),
        },
        _ => Some(Node::Erased),
    }
}

/// The `SmeltCcTrace` impls of the traced reference record `declared`: its
/// handle owns one edge, to its cell, and its inner record owns the edges of
/// its traced fields. `name`/`inner` are the handle's and inner record's Rust
/// names, and `impl_generics`/`type_args` their generic spellings.
///
/// Clearing a garbage record takes its whole inner value, leaving the
/// record's `Default` (every reference record's inner type has one: the
/// handle's `Default` builds it). That clears every field at once, a bare
/// function field included (there is no generic "empty" `Rc<dyn Fn(..)>`), and
/// spells no field type a second time. A garbage record is never read again,
/// so the default contents are never observed.
pub(crate) fn record_trace_impls(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    names: (&str, &str),
    impl_generics: &str,
    type_args: &str,
    declared: Symbol,
    fields: &[smelt_mir::MirField],
) -> String {
    let (name, inner) = names;
    let plan = context.cycle_plan();
    let mut edges = String::new();
    for field in fields.iter().filter(|field| {
        plan.traces(field.ty)
            && !crate::presence_storage::is_presence_field(mir, declared, field.name)
    }) {
        let field_name = context.names().field(mir, field.name).into_string();
        let _ = write!(edges, " self.{field_name}.smelt_cc_edges(smelt_cc);");
    }
    format!(
        "impl{impl_generics} SmeltCcTrace for {name}{type_args} {{ fn smelt_cc_edges(&self, smelt_cc: &mut SmeltCcEdges) {{ smelt_cc.cell(&self.0); }} }}\n\
         impl{impl_generics} SmeltCcTrace for {inner}{type_args} {{ fn smelt_cc_edges(&self, smelt_cc: &mut SmeltCcEdges) {{{edges} }} fn smelt_cc_clear(&mut self, smelt_sink: &mut SmeltCcSink) {{ smelt_sink.keep(::std::mem::take(self)); }} }}"
    )
}

/// The statement a root record's handle `Drop` runs: a handle dropped while
/// others remain releases a candidate root.
pub(crate) const RELEASE_STATEMENT: &str = "smelt_cc_release(&self.0);";

/// The `Drop` of a root record `name` that has no other `Drop`.
pub(crate) fn root_drop_impl(name: &str) -> String {
    format!("impl Drop for {name} {{ fn drop(&mut self) {{ {RELEASE_STATEMENT} }} }}")
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a malformed shared case fails the test"
)]
mod tests {
    //! The shared cases of `proofs/src/Cycle.antt`, run on the Rust.

    use std::collections::HashMap;

    use super::{TypeEdge, traced_components};

    /// The member `name` of `value`, read as a `T`.
    fn member<T: serde::de::DeserializeOwned>(value: &serde_json::Value, name: &str) -> T {
        let found = value.get(name).expect("the member is there").clone();
        serde_json::from_value(found).expect("the member has its shape")
    }

    #[test]
    fn the_shared_cases_hold() {
        let text = include_str!("../../../proofs/cases/cycles.json");
        let file: serde_json::Value = serde_json::from_str(text).expect("the cases are JSON");
        let cases: Vec<serde_json::Value> = member(&file, "cases");
        assert_ne!(cases, Vec::<serde_json::Value>::new());
        for case in &cases {
            let components: Vec<Vec<String>> = member(case, "components");
            let number_of: HashMap<String, usize> = components
                .into_iter()
                .enumerate()
                .flat_map(|(number, names)| names.into_iter().map(move |name| (name, number)))
                .collect();
            let component = |name: &str| *number_of.get(name).expect("a type of the case");
            let links: Vec<(String, String, String)> = member(case, "edges");
            let edges: Vec<TypeEdge> = links
                .iter()
                .map(|(from, to, when)| TypeEdge {
                    from: component(from),
                    to: component(to),
                    late: match when.as_str() {
                        "late" => true,
                        "early" => false,
                        other => panic!("unknown kind of edge `{other}`"),
                    },
                })
                .collect();
            let asked: String = member(case, "type");
            let answer = traced_components(&edges).map_or("malformed", |traced| {
                if traced.contains(&component(&asked)) {
                    "traced"
                } else {
                    "plain"
                }
            });
            let stated: String = member(case, "answer");
            let name: String = member(case, "name");
            assert_eq!(answer, stated, "case {name}");
        }
    }
}
