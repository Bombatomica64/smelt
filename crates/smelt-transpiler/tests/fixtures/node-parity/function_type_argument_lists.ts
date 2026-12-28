// A class of functions and a class of a list of functions share the list they are given.
type F = () => number;
class Em<T> { private all: T[] = []; on(f: T): () => void { this.all.push(f); return () => { this.all = this.all.filter((g) => g !== f); }; } each(run: (f: T) => void): void { for (const f of this.all) run(f); } }
const e = new Em<F>();
let sum = 0;
const one: F = () => 1;
const off = e.on(one);
e.on(() => 10);
e.each((f) => { sum += f(); });
console.log(sum);
off();
e.each((f) => { sum += f(); });
console.log(sum);
class Hold<T> { list: T; constructor(list: T) { this.list = list; } get(): T { return this.list; } }
const fs: F[] = [one];
const h = new Hold<F[]>(fs);
fs.push(() => 7);
console.log(h.get().length, h.get() === fs, h.list[1]());
h.get().push(one);
console.log(fs.length, fs[2] === one);

// A list of pairs a class at an open or a function type hands out is its own list
type NodeParams = Record<string, string>;
type Found<T> = [[T, NodeParams][]];
class Node2<T> {
  kept: [T, NodeParams][] = [];
  insert(handler: T): void { this.kept.push([handler, { a: "1" }]); }
  search(path: string): Found<T> { return [this.kept]; }
}
const node = new Node2();
node.insert("root");
const [res] = node.search("/");
res.push(["late", {}]);
console.log(res.length, node.kept.length, node.search("/")[0] === res);
const typed = new Node2<() => string>();
typed.insert(() => "x");
const [found] = typed.search("/");
found.push([() => "y", {}]);
console.log(found.length, typed.kept.length, found[0][0](), typed.kept[1][0](), typed.kept === found);
