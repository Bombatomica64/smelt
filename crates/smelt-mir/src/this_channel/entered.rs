//! Which frames a call that installs a receiver can enter, and which hand on what
//! they find in the channel: the two sets behind [`super`]'s rule.

use smelt_hir::{ClosureThis, Runs, StaticMember};

use super::blocks_read_frame_this;
use crate::shared_storage::is_scalar;
use crate::{
    BodyOwner, Callee, ClosureId, HirOrigin, LocalId, Mir, MirBody, MirGlobalInit, Operand, Place,
    Rvalue, SiteLookup, Statement, Terminator,
};

/// A body, a local that may hold a function, or [`UNKNOWN`] code.
///
/// The bodies come after it, functions before closures, then the locals of each.
type Node = usize;

/// Code that is not known.
const UNKNOWN: Node = 0;

/// The frames that must clear the channel at entry.
#[derive(Debug)]
pub struct ClearingFrames {
    /// How many functions the program has.
    functions: usize,
    /// Whether each node clears it.
    clears: Vec<bool>,
}

impl ClearingFrames {
    /// Those of `mir`.
    #[must_use]
    pub fn of(mir: &Mir) -> Self {
        let graph = Graph::of(mir);
        Self {
            functions: mir.functions.len(),
            clears: graph.clearing(),
        }
    }

    /// Whether the frame of `body` is one.
    #[must_use]
    pub fn contains(&self, body: BodyOwner) -> bool {
        let node = body_node(self.functions, body);
        self.clears.get(node).copied().unwrap_or(true)
    }
}

/// The node of `body` in a program of so many `functions`.
fn body_node(functions: usize, body: BodyOwner) -> Node {
    let position = match body {
        BodyOwner::Function(id) => id.index(),
        BodyOwner::Closure(id) => functions.saturating_add(id.index()),
    };
    position.saturating_add(1)
}

/// What the bodies of a program call, and where its function values go.
#[derive(Debug, Default)]
struct Graph {
    /// How many nodes there are.
    size: usize,
    /// The frames that take the receiver.
    takers: Vec<Node>,
    /// The bodies that are no frame of their own: the wrapper of a function item
    /// leaves the channel to the item.
    wrappers: Vec<Node>,
    /// `(from, to)`: what `from` is or holds is stored into `to`.
    flows: Vec<(Node, Node)>,
    /// `(body, callee)`: the body calls it and installs no receiver.
    calls: Vec<(Node, Node)>,
    /// The nodes in which a call that installs a receiver can find a function.
    exposed: Vec<Node>,
}

impl Graph {
    /// Whether each node is a frame that must clear the channel.
    fn clearing(&self) -> Vec<bool> {
        let is_wrapper = self.marked(&self.wrappers);
        let origins = self.flows.iter().map(|(from, to)| (*to, *from));
        // What enters a wrapper enters the item.
        let calls = self.calls.iter().copied();
        let wrapped = calls.filter(|(body, _)| holds(&is_wrapper, *body));
        let entered = self.reached(&self.exposed, origins.chain(wrapped));

        // A frame that can be entered so clears the channel before it calls.
        let clears = |body: Node| holds(&entered, body) && !holds(&is_wrapper, body);
        let callers = self.calls.iter().filter(|(body, _)| !clears(*body));
        let mut readers = self.takers.clone();
        readers.push(UNKNOWN);
        let hands_on = self.reached(&readers, callers.map(|(body, callee)| (*callee, *body)));

        let takes = self.marked(&self.takers);
        let mut clearing = vec![false; self.size];
        for (body, callee) in &self.calls {
            if let Some(slot) = clearing.get_mut(*body)
                && clears(*body)
                && !holds(&takes, *body)
                && holds(&hands_on, *callee)
            {
                *slot = true;
            }
        }
        clearing
    }

    /// Whether each node is one of `nodes`.
    fn marked(&self, nodes: &[Node]) -> Vec<bool> {
        self.reached(nodes, std::iter::empty())
    }

    /// Whether `edges` lead to each node from one of `starts`, these included.
    fn reached(&self, starts: &[Node], edges: impl Iterator<Item = (Node, Node)>) -> Vec<bool> {
        let mut targets = vec![Vec::new(); self.size];
        for (from, to) in edges {
            if let Some(next) = targets.get_mut(from) {
                next.push(to);
            }
        }
        let mut reached = vec![false; self.size];
        let mut pending = starts.to_vec();
        while let Some(node) = pending.pop() {
            if let (Some(seen), Some(next)) = (reached.get_mut(node), targets.get(node))
                && !std::mem::replace(seen, true)
            {
                pending.extend(next);
            }
        }
        reached
    }
}

/// Whether `nodes` says so of `node`.
fn holds(nodes: &[bool], node: Node) -> bool {
    nodes.get(node).copied().unwrap_or(true)
}

impl Graph {
    /// The graph of `mir`.
    fn of(mir: &Mir) -> Self {
        let mut size = body_node(mir.functions.len(), BodyOwner::Closure(ClosureId(0)))
            .saturating_add(mir.closures.len());
        let mut first_locals = Vec::new();
        for body in mir.bodies() {
            first_locals.push(size);
            size = size.saturating_add(body.locals.len());
        }
        let mut graph = Self {
            size,
            ..Self::default()
        };
        let functions = mir.functions.len();
        for function in &mir.functions {
            // A member of a class is found through its instances.
            if !matches!(function.origin, HirOrigin::Body(_)) {
                graph
                    .exposed
                    .push(body_node(functions, BodyOwner::Function(function.id)));
            }
        }
        for global in &mir.globals {
            // The first read of the global runs it, in whatever frame that is.
            if let MirGlobalInit::Call(function) = global.init {
                graph
                    .exposed
                    .push(body_node(functions, BodyOwner::Function(function)));
            }
        }
        for (closure, site) in mir.closures.iter().zip(mir.closure_sites()) {
            if !matches!(site, SiteLookup::One(_)) {
                graph
                    .exposed
                    .push(body_node(functions, BodyOwner::Closure(closure.id)));
            }
        }
        for body in mir.bodies() {
            let node = body_node(functions, body.owner);
            let binding = match body.owner {
                BodyOwner::Function(_) => None,
                BodyOwner::Closure(id) => mir.closure(id).map(|closure| closure.this_binding),
            };
            let is_wrapper = binding == Some(ClosureThis::Forwarded);
            if is_wrapper {
                graph.wrappers.push(node);
            } else if binding != Some(ClosureThis::Lexical)
                && blocks_read_frame_this(mir, body.blocks)
            {
                graph.takers.push(node);
            }
            BodyReader {
                graph: &mut graph,
                mir,
                first_locals: &first_locals,
                node,
                body,
                is_wrapper,
            }
            .read();
        }
        graph
    }
}

/// Adds what one body does to the graph.
struct BodyReader<'g, 'm> {
    /// The graph.
    graph: &'g mut Graph,
    /// The program.
    mir: &'m Mir,
    /// The node of the first local of each body, functions first.
    first_locals: &'g [Node],
    /// The body's node.
    node: Node,
    /// The body.
    body: MirBody<'m>,
    /// Whether it leaves the channel to what it calls: a call there installs the
    /// receiver that the body was given.
    is_wrapper: bool,
}

impl<'m> BodyReader<'_, 'm> {
    /// Adds every statement and terminator.
    fn read(&mut self) {
        for block in self.body.blocks {
            for statement in &block.statements {
                match statement {
                    Statement::Assign { dest, value }
                    | Statement::AssignPlace {
                        place: Place::Local(dest),
                        value,
                    } => self.add_value(value, Some(*dest)),
                    Statement::AssignPlace { value, .. } => self.add_value(value, None),
                    Statement::DictEntryUpdate { default, value, .. } => {
                        self.expose(default);
                        self.add_value(value, None);
                    }
                    Statement::StorageLive(_) => {}
                }
            }
            if let Some(terminator) = &block.terminator {
                self.add_terminator(terminator);
            }
        }
    }

    /// The node of the local `local` of the body `body`.
    fn local_of(&self, body: Node, local: LocalId) -> Node {
        let start = body.checked_sub(1).and_then(|at| self.first_locals.get(at));
        start.map_or(UNKNOWN, |first| first.saturating_add(local.index()))
    }

    /// The node of the local that `operand` is, whole.
    fn whole(&self, operand: &Operand) -> Option<Node> {
        Some(self.local_of(self.node, operand.local()?))
    }

    /// Adds that a call which installs a receiver can find what `operand` is.
    fn expose(&mut self, operand: &Operand) {
        let node = self.whole(operand);
        self.graph.exposed.extend(node);
    }

    /// Adds that `operand` is stored into `to`. A function that is read out of
    /// something was exposed when it was put there.
    fn store(&mut self, operand: &Operand, to: Node) {
        if let Some(from) = self.whole(operand) {
            self.graph.flows.push((from, to));
        }
    }

    /// Adds a call of `callee`, which installs no receiver.
    fn call(&mut self, callee: Node) {
        self.graph.calls.push((self.node, callee));
    }

    /// Adds that `value` is evaluated, and stored into `dest` or somewhere else.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the values that are a function as they stand are named; any other is an operation"
    )]
    fn add_value(&mut self, value: &'m Rvalue, dest: Option<LocalId>) {
        let target = dest.map(|local| self.local_of(self.node, local));
        match value {
            Rvalue::Use(operand)
            | Rvalue::StoreBack(operand)
            | Rvalue::PresentValue { value: operand, .. } => match target {
                Some(to) => self.store(operand, to),
                None => self.expose(operand),
            },
            Rvalue::Closure { id, captures } => {
                let closure = body_node(self.mir.functions.len(), BodyOwner::Closure(*id));
                match target {
                    Some(to) => self.graph.flows.push((closure, to)),
                    None => self.graph.exposed.push(closure),
                }
                self.add_captures(*id, closure, captures);
            }
            _ => self.add_operation(value),
        }
    }

    /// Adds that a closure and the body that creates it share what it captures:
    /// each sees what the other stores there.
    fn add_captures(&mut self, id: ClosureId, closure: Node, captures: &[Operand]) {
        let targets = self.mir.closure(id).map_or(&[][..], |made| &made.captures);
        for (capture, operand) in targets.iter().zip(captures) {
            if let (Some(target), Some(outside)) = (capture.target_local, self.whole(operand)) {
                let inside = self.local_of(closure, target);
                self.graph
                    .flows
                    .extend([(outside, inside), (inside, outside)]);
            }
        }
    }

    /// Adds what an operation calls, and that it can keep what it is given.
    fn add_operation(&mut self, value: &'m Rvalue) {
        let runs_unknown = value.runs().iter().any(|code| match code {
            Runs::Invokes(..) => true,
            Runs::Calls(values) => values.iter().any(|called| self.may_be_function(called)),
            // The class that a static method runs on is a value.
            Runs::Anything => !matches!(
                value,
                Rvalue::StaticDispatch {
                    member: StaticMember::ClassValue,
                    ..
                }
            ),
            // A getter, a setter, a conversion or a comparison is called on the object
            // it was found in.
            Runs::OwnGetters(_)
            | Runs::Extracts(..)
            | Runs::Iterates(_)
            | Runs::Spreads(_)
            | Runs::Accessors(_)
            | Runs::Member(..)
            | Runs::Element(..)
            | Runs::Length(_)
            | Runs::Converts(..)
            | Runs::Compares(_)
            | Runs::Names(..)
            | Runs::Keys(..) => false,
        });
        if runs_unknown {
            self.call(UNKNOWN);
        }
        let plain = called_plainly(value).filter(|_| !self.is_wrapper);
        value.reads(|operand| {
            if plain.is_none_or(|called| !std::ptr::eq(called, operand)) {
                self.expose(operand);
            }
        });
    }

    /// Whether `operand` can be a function.
    fn may_be_function(&self, operand: &Operand) -> bool {
        let held = operand
            .local()
            .and_then(|local| self.body.local_decl(local));
        held.map_or(!matches!(operand, Operand::Const(_)), |decl| {
            !is_scalar(&self.mir.types, decl.ty)
        })
    }

    /// Adds what a terminator calls and where it puts values.
    fn add_terminator(&mut self, terminator: &'m Terminator) {
        match terminator {
            Terminator::Call {
                callee, args, dest, ..
            } => {
                let mut params: &[LocalId] = &[];
                let mut entered = UNKNOWN;
                match callee {
                    Callee::Static(function, _) => {
                        entered =
                            body_node(self.mir.functions.len(), BodyOwner::Function(*function));
                        params = self
                            .mir
                            .function(*function)
                            .map_or(&[], |found| &found.params);
                        self.call(entered);
                    }
                    // The body of a base constructor is written again for the
                    // derived instance.
                    Callee::BaseInit(_) => self.call(UNKNOWN),
                    Callee::Indirect(called) => {
                        self.call(UNKNOWN);
                        if self.is_wrapper {
                            self.expose(called);
                        }
                    }
                    Callee::Op(value, _) => self.add_value(value, Some(*dest)),
                    // It calls no function it is given.
                    Callee::Builtin(_) => {}
                }
                for (position, argument) in args.iter().enumerate() {
                    match params.get(position) {
                        Some(param) => self.store(argument, self.local_of(entered, *param)),
                        None => self.expose(argument),
                    }
                }
            }
            Terminator::Await { future, .. } => {
                self.call(UNKNOWN);
                self.expose(future);
            }
            Terminator::Return(value) | Terminator::Throw(value) => self.expose(value),
            Terminator::Goto(_) | Terminator::Switch { .. } | Terminator::Match { .. } => {}
        }
    }
}

/// The function that `value` calls without a receiver and does not keep.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations that do so are named; any other may keep the function or install a receiver"
)]
const fn called_plainly(value: &Rvalue) -> Option<&Operand> {
    match value {
        Rvalue::ClosureCall { callee: called, .. }
        | Rvalue::ClosureCallSpread { callee: called, .. }
        | Rvalue::ClosureCallRest { callee: called, .. }
        | Rvalue::ListCallback {
            callback: called, ..
        }
        | Rvalue::ListReduce {
            callback: called, ..
        }
        | Rvalue::ListFromLengthMap {
            callback: called, ..
        }
        | Rvalue::RegexReplaceCallback {
            callback: called, ..
        } => Some(called),
        Rvalue::ListSort { comparator, .. } => comparator.as_ref(),
        _ => None,
    }
}

#[cfg(test)]
mod cases;
