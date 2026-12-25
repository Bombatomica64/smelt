// An object without an optional property, seen at a type that declares it, is one
// object: what is written there, the new property included, is the object's.
interface Item { a: number; b?: string }
interface Bare { a: number }
const list: Item[] = [];
const o: Bare = { a: 9 };
list.push(o);
o.a = 10;
const first = list[0]!;
console.log(first.a, first.b, "b" in first, first === o, Object.keys(o).join());
first.b = "s";
console.log(first.b, "b" in first, Object.keys(o).join(), Object.keys(first).join(), JSON.stringify(o), o);
first.b = undefined;
console.log(first.b, "b" in first, Object.keys(o).join(), JSON.stringify(o));
delete first.b;
console.log(first.b, "b" in first, Object.keys(o).join(), JSON.stringify(first));
// Held longer than the call, and written from both sides.
class Six { constructor(public n: number) {} }
interface Named { n: number; name?: string; tags?: string[] }
let kept: Named | undefined;
function six(v: Named): void { console.log(v.name === undefined, v.name ?? "none"); v.n = 9; v.name = "nine"; kept = v; }
const f = new Six(6);
six(f);
f.n += 1;
console.log(f.n, f, kept?.n, kept?.name, kept === f);
if (kept) { kept.tags = ["x"]; kept.tags.push("y"); }
console.log(JSON.stringify(f), kept?.tags?.length);
// The same absence through an optional, a union arm, a property and a second view.
interface Holder { item?: Item; either: Item | string }
const p: Bare = { a: 1 }, q: Bare = { a: 2 };
const holder: Holder = { item: p, either: q };
if (holder.item) holder.item.b = "p";
if (typeof holder.either !== "string") { holder.either.b = "q"; holder.either.a = 20; }
interface Wider { a: number; b?: string | number }
function widen(i: Item): Wider { return i; }
const wide = widen(p);
console.log(JSON.stringify([p, q]), wide.b, wide === p, q.a);
wide.b = "again";
console.log(holder.item?.b, JSON.stringify(p));
// Several optional properties, and a spread of the view.
interface Options { size: number; depth?: number; deep?: boolean }
interface Sized { size: number }
function fill(options: Options): Options { options.depth ??= 3; if (!options.deep) options.deep = true; return options; }
const sized: Sized = { size: 1 };
const filled = fill(sized);
console.log({ ...filled }, filled === fill(sized), sized);
export {};
