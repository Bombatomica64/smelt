//! The strongly connected components of a graph.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};

/// The strongly connected component of each of `nodes`, numbered so that no edge
/// leads to a higher number.
///
/// Tarjan's algorithm, iteratively: a graph of types or calls can be deep. A
/// component is finished after all it leads to.
///
/// `successors` answers the nodes one leads to, in a fixed order. One that is
/// not among `nodes` is numbered too.
#[must_use]
pub fn strong_components<N: Copy + Eq + Hash>(
    nodes: impl IntoIterator<Item = N>,
    successors: impl Fn(N) -> Vec<N>,
) -> HashMap<N, usize> {
    let mut index_of: HashMap<N, usize> = HashMap::new();
    let mut low: HashMap<N, usize> = HashMap::new();
    let mut component_of: HashMap<N, usize> = HashMap::new();
    let mut stack: Vec<N> = Vec::new();
    let mut next_component = 0_usize;
    for root in nodes {
        if index_of.contains_key(&root) {
            continue;
        }
        let mut frames = vec![Frame::enter(
            root,
            &successors,
            &mut index_of,
            &mut low,
            &mut stack,
        )];
        while let Some(frame) = frames.last_mut() {
            let node = frame.node;
            if let Some(next) = frame.pending.next() {
                if let Some(next_at) = index_of.get(&next).copied() {
                    // A visited node with no component yet is on the stack.
                    if !component_of.contains_key(&next) {
                        lower(&mut low, node, next_at);
                    }
                } else {
                    frames.push(Frame::enter(
                        next,
                        &successors,
                        &mut index_of,
                        &mut low,
                        &mut stack,
                    ));
                }
                continue;
            }
            frames.pop();
            let lowest = low.get(&node).copied().unwrap_or(usize::MAX);
            if let Some(parent) = frames.last() {
                lower(&mut low, parent.node, lowest);
            }
            if Some(&lowest) == index_of.get(&node) {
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

/// Those of `edges` that are on a cycle: `component_of`, the components of the
/// graph they are of, has both ends in one.
///
/// A recursion has no end of instances exactly where one of these grows: gives a
/// type parameter a type that is larger than the parameter it comes from
/// (`Endless.antt`).
pub fn edges_on_cycles<N: Copy + Eq + Hash, S: BuildHasher>(
    component_of: &HashMap<N, usize, S>,
    edges: impl IntoIterator<Item = (N, N)>,
) -> impl Iterator<Item = (N, N)> {
    edges.into_iter().filter(|(from, to)| {
        component_of
            .get(from)
            .is_some_and(|own| component_of.get(to) == Some(own))
    })
}

/// A node being visited, and the successors still to look at.
struct Frame<N> {
    /// The node.
    node: N,
    /// Its successors not looked at yet.
    pending: std::vec::IntoIter<N>,
}

impl<N: Copy + Eq + Hash> Frame<N> {
    /// Number `node` and put it on the `stack`.
    fn enter(
        node: N,
        successors: &impl Fn(N) -> Vec<N>,
        index_of: &mut HashMap<N, usize>,
        low: &mut HashMap<N, usize>,
        stack: &mut Vec<N>,
    ) -> Self {
        let index = index_of.len();
        index_of.insert(node, index);
        low.insert(node, index);
        stack.push(node);
        Self {
            node,
            pending: successors(node).into_iter(),
        }
    }
}

/// Lower the lowest index reached from `node` to `reached`, if it is lower.
fn lower<N: Copy + Eq + Hash>(low: &mut HashMap<N, usize>, node: N, reached: usize) {
    let lowest = low.entry(node).or_insert(reached);
    *lowest = (*lowest).min(reached);
}

#[cfg(test)]
mod tests {
    use super::{edges_on_cycles, strong_components};

    /// A cycle is one component, and what it leads to is numbered before it.
    #[test]
    fn a_cycle_is_one_component_after_what_it_leads_to() {
        let edges = |node: u32| match node {
            0 => vec![1],
            1 => vec![2, 3],
            2 => vec![0],
            3 => vec![4],
            _ => Vec::new(),
        };
        let found = strong_components(0..5, edges);
        let number = |node: u32| found.get(&node).copied();
        assert_eq!(number(0), number(1));
        assert_eq!(number(1), number(2));
        assert!(number(4) < number(3) && number(4).is_some());
        assert!(number(3) < number(0));
        let on_cycles = edges_on_cycles(&found, [(0, 1), (1, 3), (2, 0), (3, 4)]);
        assert_eq!(on_cycles.collect::<Vec<_>>(), [(0, 1), (2, 0)]);
    }

    #[test]
    fn two_cycles_through_one_node_are_one_component() {
        let found = strong_components(0..4, |node: usize| match node {
            0 => vec![1, 2],
            2 => vec![3],
            _ => vec![0],
        });
        assert!(found.len() == 4 && found.values().all(|component| *component == 0));
    }

    #[test]
    fn a_long_chain_does_not_exhaust_the_stack() {
        const LENGTH: usize = 200_000;
        let next = |node: usize| (node < LENGTH).then(|| node + 1).into_iter().collect();
        let found = strong_components(0..=LENGTH, next);
        assert_eq!(found.get(&0), Some(&LENGTH));
    }
}
