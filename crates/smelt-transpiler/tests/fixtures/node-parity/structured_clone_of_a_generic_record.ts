export {};
interface Box<T> { value: T; tags: string[] }
interface Pair<A, B> { left: A; right?: B; more: Map<string, A> }
interface Tree<T> { item: T; children: Tree<T>[]; up?: Tree<T> }

// A list and a record inside are copied, at the type they have.
const box: Box<number[]> = { value: [1, 2], tags: ["a"] };
const copy = structuredClone(box);
copy.value.push(3);
copy.tags.push("b");
console.log(JSON.stringify(box), JSON.stringify(copy), copy.value.length);

// Two instances of one record, one inside the other.
const pair: Pair<Box<string>, number> = { left: { value: "s", tags: [] }, more: new Map() };
pair.more.set("same", pair.left);
const both = structuredClone(pair);
both.left.value = "changed";
console.log(pair.left.value, both.left.value, both.more.get("same")?.value, both.more.get("same") === both.left);
console.log("right" in both, both.left === pair.left);

// A cycle is a cycle of the copies.
const root: Tree<string> = { item: "root", children: [] };
root.children.push({ item: "leaf", children: [], up: root });
const tree = structuredClone(root);
tree.item = "new";
console.log(tree.children[0].up === tree, tree.children[0].up?.item, root.children[0].up?.item);

// Under a type parameter, the caller's object is left alone too.
function detached<T>(value: T): Box<T> { return structuredClone({ value, tags: ["t"] } as Box<T>); }
const inner = { n: 1 };
const held = detached(inner);
held.value.n = 2;
console.log(inner.n, held.value.n, held.tags.join());

// What an object owns beyond its type is copied with it.
const more = structuredClone({ value: 4, tags: [], extra: { deep: [1] } } as Box<number>);
console.log(JSON.stringify(more), Object.keys(more).join());

// A function inside is refused as Node refuses it.
const bad: Box<() => number> = { value: () => 1, tags: [] };
try { structuredClone(bad); console.log("copied"); }
catch (error) { console.log((error as Error).name); }

class Cell<T> {
  constructor(public held: T, public seen: T[]) {}
  last(): T { return this.seen[this.seen.length - 1]; }
}
const cell = new Cell("a", ["b", "c"]);
const twin = structuredClone(cell);
twin.seen.push("d");
console.log(twin.held, cell.seen.length, twin.seen.length);
