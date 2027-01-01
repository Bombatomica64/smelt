//! Emission tests for the cycle plan (`crate::cycle_collection`): which
//! programs carry the cycle collector, and which values it traces.

use super::{source_for, source_for_py};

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

/// A record whose references only its constructor stores is built from older
/// values alone, so it is on no cycle: a tree, and a list grown at its head with
/// a field cleared later.
#[test]
fn a_record_built_once_carries_no_collector() {
    for program in [
        r"
class Tree { left: Tree | null; right: Tree | null; constructor(l: Tree | null, r: Tree | null) { this.left = l; this.right = r; } }
function make(depth: number): Tree { return depth === 0 ? new Tree(null, null) : new Tree(make(depth - 1), make(depth - 1)); }
function count(tree: Tree | null): number { return tree === null ? 0 : 1 + count(tree.left) + count(tree.right); }
const tree = make(3);
console.log(count(tree), tree === tree.left);
",
        r"
class Cell { next: Cell | null = null; value = 0; constructor(value: number, next: Cell | null) { this.value = value; this.next = next; } bump(): void { this.value += 1; } }
let head: Cell | null = null;
for (let i = 0; i < 3; i++) head = new Cell(i, head);
if (head) { head.bump(); head.next = null; console.log(head.value); }
",
    ] {
        let source = source_for(program);
        assert!(!source.contains("SmeltCcTrace"), "{source}");
    }
}

/// A reference stored when something may already point to the record can close a
/// cycle, however it is written.
#[test]
fn a_reference_stored_later_is_traced() {
    let class = "class Peer { peer: Peer | null; size = 0; constructor(peer: Peer | null) { this.peer = peer; } bump(): void { this.size += 1; } }\nconst a = new Peer(null); const b = new Peer(a); a.bump();\n";
    for write in [
        "a.peer = b;",
        "[a.peer, b.peer] = [b, a];",
        "Object.assign(a, { peer: b });",
        "const key: 'peer' = 'peer' as 'peer'; const keys: 'peer'[] = [key]; for (const k of keys) a[k] = b;",
        "const view: any = a; view.peer = b;",
        "interface Linked { peer: Linked | null; size: number } const view: Linked = a; view.peer = b;",
        "const store = (x: Peer, y: Peer): void => { x.peer = y; }; store(a, b);",
        "class Other { peer: Peer | null = null; other = 1; } function put(x: Peer | Other): void { x.peer = b; } put(a);",
        "function put(x: { peer: Peer | null }): void { x.peer = b; } put(a);",
        "const pair: [Peer, Peer] = [a, b]; pair[0].peer = b;",
        "class Hold { static only: Peer = a; } Hold.only.peer = b;",
        "a.peer ??= b;",
    ] {
        let source = source_for(&format!(
            "{class}{write}\nconsole.log(a.size, b.peer === a);"
        ));
        assert!(
            source.contains("impl SmeltCcTrace for PeerInner"),
            "`{write}` is not traced:\n{source}"
        );
    }
}

/// A record literal is private until it is used: a field added before that is
/// early, one added after is not.
#[test]
fn a_record_literal_is_traced_only_when_written_after_it_is_shared() {
    let program = |body: &str| {
        source_for(&format!(
            "interface Item {{ next: Item | null; size: number }}\nfunction make(next: Item | null): Item {{ {body} }}\nlet head: Item | null = null;\nfor (let i = 0; i < 3; i++) head = make(head);\nif (head) {{ head.size = 7; console.log(head.size, head.next === head); }}"
        ))
    };
    let early =
        program("const item: Item = { next: null, size: 0 }; item.next = next; return item;");
    assert!(!early.contains("SmeltCcTrace"), "{early}");
    for body in [
        "const item: Item = { next: null, size: 0 }; const kept = [item]; item.next = kept[0]; return item;",
        "const item: Item = { next: null, size: 0 }; const get = (): Item => item; item.next = get(); return item;",
        "const item: Item = { next: null, size: 0 }; if (next) next.next = item; return item;",
        "const item: Item = { next: null, size: 0 }; const same = item; item.next = same; return item;",
    ] {
        let source = program(body);
        assert!(
            source.contains("impl SmeltCcTrace for ItemInner"),
            "`{body}` is not traced:\n{source}"
        );
    }
    // A parameter the function points at a new record later was the caller's.
    let source = source_for(
        "interface Item { next: Item | null; size: number }\nfunction tie(item: Item, to: Item): number { item.next = to; item = { next: null, size: 5 }; return item.size; }\nconst a: Item = { next: null, size: 0 }; const b: Item = { next: a, size: 0 };\nconst size = tie(a, b); a.size = 1; console.log(size, a.size, b.next === a);",
    );
    assert!(
        source.contains("impl SmeltCcTrace for ItemInner"),
        "a reassigned parameter is not traced:\n{source}"
    );
}

/// The same rule reads Python classes: `__init__` stores early, an attribute
/// assigned elsewhere is late, and so is one `__init__` assigns after it has
/// stored `self` or through a base's `__init__` that has.
#[test]
fn python_attributes_follow_the_same_rule() {
    let class = "class Peer:\n    def __init__(self, peer: \"Peer | None\") -> None:\n        self.peer = peer\n        self.size = 0\n    def bump(self) -> None:\n        self.size += 1\n";
    let rest = "a = Peer(None)\nb = Peer(a)\na.bump()\n";
    let early = source_for_py(&format!("{class}{rest}print(a.size, b.peer is a)\n"));
    assert!(!early.contains("SmeltCcTrace"), "{early}");
    for write in [
        "a.peer = b\n",
        "def store(x: Peer, y: Peer) -> None:\n    x.peer = y\nstore(a, b)\n",
        "a.peer, b.peer = b, a\n",
        "for x in [a]:\n    x.peer = b\n",
    ] {
        let source = source_for_py(&format!("{class}{rest}{write}print(a.size, b.peer is a)\n"));
        assert!(
            source.contains("impl SmeltCcTrace for PeerInner"),
            "`{write}` is not traced:\n{source}"
        );
    }
}

/// A constructor that hands `this` out before it is done can store a reference
/// that leads back.
#[test]
fn a_constructor_that_shares_this_is_traced() {
    for constructor in [
        "this.peer = this;",
        "shelf.last = this; this.peer = shelf.last;",
        "keep(this); this.peer = shelf.last;",
        "const self = this; shelf.last = self; this.peer = shelf.last;",
        "this.publish(); this.peer = shelf.last;",
    ] {
        let source = source_for(&format!(
            "class Shelf {{ last: Peer | null = null; }}\nconst shelf = new Shelf();\nfunction keep(peer: Peer): void {{ shelf.last = peer; }}\nclass Peer {{ peer: Peer | null = null; size = 0; publish(): void {{ shelf.last = this; }} constructor() {{ {constructor} }} bump(): void {{ this.size += 1; }} }}\nconst a = new Peer(); a.bump(); console.log(a.peer === a, a.size);"
        ));
        assert!(
            source.contains("impl SmeltCcTrace for PeerInner"),
            "`{constructor}` is not traced:\n{source}"
        );
    }
}

/// Parent <-> child links make a record that reaches itself through a
/// mutable list: it is traced, and its objects are registered when they are made. Its handle
/// has no `Drop`.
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
        source.contains("TreeNode(smelt_cc_new(TreeNodeShared {"),
        "{source}"
    );
    assert!(source.contains("smelt_slot: SmeltCcSlot,"), "{source}");
    assert!(!source.contains("impl Drop for TreeNode"), "{source}");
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
