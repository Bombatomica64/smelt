//! Emission tests for the cycle plan (`crate::cycle_collection`): which
//! programs carry the cycle collector, and which values it traces.

use super::source_for;

/// A program with no possible reference cycle carries no collector at all:
/// its output is what it was before the collector existed.
#[test]
fn an_acyclic_program_carries_no_collector() {
    let source = source_for(
        r"
class Point { x: number; y: number; constructor(x: number, y: number) { this.x = x; this.y = y; } }
function run(): number {
  const points: Point[] = [];
  for (let i = 0; i < 3; i++) points.push(new Point(i, i));
  return points.map((p) => p.x + p.y).reduce((a, b) => a + b, 0);
}
console.log(run());
",
    );
    assert!(!source.contains("SmeltCcTrace"), "{source}");
}

/// Parent <-> child links make a record that reaches itself through a
/// mutable list: it is traced, and its handle releases candidates.
#[test]
fn a_parent_child_record_is_a_collected_root() {
    let source = source_for(
        r"
class TreeNode {
  parent: TreeNode | null = null;
  children: TreeNode[] = [];
  add(child: TreeNode): void { child.parent = this; this.children.push(child); }
}
const root = new TreeNode();
root.add(new TreeNode());
console.log(root.children.length);
",
    );
    assert!(
        source.contains("impl SmeltCcTrace for TreeNodeInner"),
        "{source}"
    );
    assert!(
        source.contains(
            "impl Drop for TreeNode { fn drop(&mut self) { smelt_cc_release(&self.0); } }"
        ),
        "{source}"
    );
}

/// A constructor storing a closure that captures `this` into `this` is a
/// weak back-edge (W1), not a strong cycle: nothing is traced.
#[test]
fn a_weak_receiver_closure_is_no_cycle() {
    let source = source_for(
        r"
class Holder {
  value: number;
  read: () => number;
  constructor(value: number) {
    this.value = value;
    this.read = () => this.value;
  }
}
console.log(new Holder(3).read());
",
    );
    assert!(!source.contains("SmeltCcTrace"), "{source}");
}

/// A self-recursive local function only ever called in its frame captures
/// itself weakly (W7) and is on no cycle.
#[test]
fn a_called_only_recursive_function_is_no_cycle() {
    let source = source_for(
        r"
function countUp(base: number): number {
  const limit = 3;
  function walk(i: number): number { return i >= limit ? i : walk(i + 1); }
  return walk(base);
}
console.log(countUp(0));
",
    );
    assert!(!source.contains("SmeltCcTrace"), "{source}");
}

/// In a program that does carry the collector (erased objects referencing
/// each other), a closure capturing a callback its generic function only
/// borrows is not registered: it cannot outlive the frame, and naming the
/// borrowed `&F` capture would cost the function its generics (es-toolkit's
/// `differenceBy` was emitted erased that way).
#[test]
fn a_closure_over_a_borrowed_callback_is_not_registered() {
    let source = source_for(
        r"
export function differenceBy<T, U>(first: readonly T[], second: readonly U[], mapper: (value: T | U) => unknown): T[] {
  const seen = new Set(second.map((item) => mapper(item)));
  return first.filter((item) => !seen.has(mapper(item)));
}
const a: any = { id: 1 };
const b: any = { id: 2 };
a.b = b;
b.a = a;
console.log(differenceBy([1, 2, 3], [2], (x) => x).length, a.b.a.id);
",
    );
    assert!(source.contains("fn smelt_cc_collect"), "{source}");
    assert!(source.contains("fn difference_by<T"), "{source}");
    assert!(!source.contains("mapper.smelt_cc_edges"), "{source}");
}

/// The same holds one closure level down: a callback created inside another
/// callback, capturing that callback's copy of a borrowed `&dyn Fn` parameter
/// (radash's `merge`: the `find` callback inside the `reduce` callback). The
/// capture is still the borrow, which has no `SmeltCcTrace` edges, so
/// registering it did not compile.
#[test]
fn a_closure_over_an_enclosing_closures_borrowed_callback_is_not_registered() {
    let source = source_for(
        r"
export const merge = <T>(root: readonly T[], others: readonly T[], matcher: (item: T) => any) => {
  return root.reduce((acc, r) => {
    const matched = others.find((o) => matcher(r) === matcher(o));
    if (matched) acc.push(matched);
    else acc.push(r);
    return acc;
  }, [] as T[]);
};
const a: any = { id: 1 };
const b: any = { id: 2 };
a.b = b;
b.a = a;
a.f = () => a.id;
console.log(merge([1, 2], [2], (x) => x).length, a.b.a.id);
",
    );
    assert!(source.contains("fn smelt_cc_collect"), "{source}");
    assert!(!source.contains("matcher.smelt_cc_edges"), "{source}");
}
