// An object inside itself prints as `[Circular *n]`, and starts with `<ref *n>`.
class Node1 {
  next: Node1 | null = null;
  constructor(public n: number) {}
}
const alone = new Node1(1);
alone.next = alone;
console.log(alone);
const left = new Node1(1);
const right = new Node1(2);
left.next = right;
right.next = left;
console.log(left);
console.log(right, "x", left);
console.log([left, left]);
console.log({ left, k: 1 });

// Lists, maps and sets that hold themselves.
const list: unknown[] = [1];
list.push(list);
console.log(list);
const map = new Map<string, unknown>();
map.set("me", map);
console.log(map);
const set = new Set<unknown>();
set.add(set);
set.add(1);
console.log(set);
console.log(new Map<Node1, Node1>([[alone, alone]]));

// Through a list, seen from each of the objects on the cycle.
interface Tree { v: number; kids: Tree[]; up?: Tree }
const root: Tree = { v: 1, kids: [] };
root.kids.push({ v: 2, kids: [], up: root });
console.log(root);
console.log(root.kids);
console.log(root.kids[0]);

// Two cycles, numbered in the order they are found, on several lines.
class Branch {
  l?: Branch;
  r?: Branch;
  p?: Branch;
  constructor(public k: string) {}
}
const tree = new Branch("t");
tree.l = new Branch("l");
tree.r = new Branch("r");
tree.l.p = tree;
tree.r.p = tree;
tree.l.l = tree.l;
console.log(tree);
const both: any = { x: {}, y: {} };
both.x.back = both;
both.y.x = both.x;
both.x.self = both.x;
console.log(both);

// A typed object held as `unknown`, alone and inside itself.
const held: unknown = left;
console.log(held);
class Carrier {
  tag = "c";
  payload: unknown = null;
}
const carrier = new Carrier();
carrier.payload = [carrier];
console.log(carrier);
console.log([carrier.payload]);

// Generic and inherited objects.
class Cell<T> {
  peer: Cell<T> | undefined;
  constructor(public value: T) {}
}
const cell = new Cell("v");
cell.peer = cell;
console.log(cell);
class Animal {
  friend: Animal | null = null;
  name = "a";
}
class Dog extends Animal {
  loud = true;
}
const dog = new Dog();
dog.friend = new Animal();
dog.friend.friend = dog;
console.log(dog);

// Through an interface the class answers with a getter.
interface Peer { up: Peer; n: number }
class Linked {
  peer: Peer | null = null;
  constructor(public n: number) {}
  get up(): Peer { return this; }
}
const linked = new Linked(1);
linked.peer = linked.up;
console.log(linked);

// The reference counts toward the width of the line.
class Wide {
  me: Wide | null = null;
  constructor(public text: string) {}
}
for (const width of [26, 27, 28, 34, 35, 36]) {
  const wide = new Wide("-".repeat(width));
  wide.me = wide;
  console.log(wide);
}

// The same object twice is not a cycle, and an object deeper than the shown
// levels is folded as before.
const twice = { q: 1 };
console.log([twice, twice], { a: twice, b: twice });
const chain = new Node1(1);
chain.next = new Node1(2);
chain.next.next = new Node1(3);
chain.next.next.next = new Node1(4);
chain.next.next.next.next = chain;
console.log(chain);
console.error(alone);
