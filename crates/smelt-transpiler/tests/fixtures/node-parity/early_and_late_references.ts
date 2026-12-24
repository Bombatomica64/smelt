// Records whose references are stored before anything points to them, beside
// records that form cycles, while enough garbage is made for collections to run.
class Tree {
  left: Tree | null;
  right: Tree | null;
  constructor(left: Tree | null, right: Tree | null) { this.left = left; this.right = right; }
  count(): number { return 1 + (this.left?.count() ?? 0) + (this.right?.count() ?? 0); }
}
function grow(depth: number): Tree {
  return depth === 0 ? new Tree(null, null) : new Tree(grow(depth - 1), grow(depth - 1));
}

interface Item { next: Item | null; label: string }
function push(next: Item | null, label: string): Item {
  const item: Item = { next: null, label };
  item.next = next;
  return item;
}

class Shape {
  size = 0;
  name: string;
  constructor(name: string) { this.name = name; }
}
class Named extends Shape {
  inner: Named | null;
  constructor(name: string, inner: Named | null) { super(name); this.inner = inner; }
}

class Person {
  partner: Person | null = null;
  name: string;
  tree: Tree;
  constructor(name: string, tree: Tree) { this.name = name; this.tree = tree; }
}
function marry(a: Person, b: Person): void { a.partner = b; b.partner = a; }

class Ring {
  prev: Ring | null = null; next: Ring | null = null; id: number;
  constructor(id: number) { this.id = id; this.prev = this; this.next = this; }
  insert(id: number): Ring {
    const added = new Ring(id);
    added.prev = this; added.next = this.next;
    if (this.next) this.next.prev = added;
    this.next = added;
    return added;
  }
}

class Holder { last: Echo | null = null; }
class Echo {
  self: Echo | null;
  id: number;
  constructor(holder: Holder, id: number) { this.id = id; holder.last = this; this.self = holder.last; }
}

const kept: Person[] = [];
let list: Item | null = null;
let echoes = 0;
for (let i = 0; i < 6000; i++) {
  const a = new Person("a" + i, grow(2));
  const b = new Person("b" + i, a.tree);
  marry(a, b);
  if (i % 1000 === 0) kept.push(a);
  list = push(i % 50 === 0 ? null : list, "item " + i);
  const echo = new Echo(new Holder(), i);
  if (echo.self === echo) echoes += echo.id % 2;
}
for (const person of kept) {
  console.log(person.name, person.partner?.name, person.partner?.partner === person, person.tree.count(), person.tree === person.partner?.tree);
}
let length = 0;
for (let at = list; at !== null; at = at.next) length++;
console.log(length, list?.label, list?.next?.label, echoes);

const shape = new Named("outer", new Named("inner", null));
shape.size = 3;
console.log(shape.name, shape.inner?.name, shape.inner?.inner, shape.size);

let ring = new Ring(0);
for (let i = 1; i < 5; i++) ring = ring.insert(i);
const ids: number[] = [];
let at: Ring | null = ring;
do { ids.push(at.id); at = at.next; } while (at !== null && at !== ring);
console.log(ids.join(" "), ring.prev?.next === ring, ring.next?.prev === ring);
const tree = grow(4);
console.log(tree.count(), tree.left === tree.right);
