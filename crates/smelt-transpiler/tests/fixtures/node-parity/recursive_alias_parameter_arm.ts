// An arm that is the type parameter itself, or a dictionary of it, inside a generic alias or record.
type R<T> = T | { l: R<T>; r: R<T> };
interface Box<T> { v: T | string; many: (T | string)[]; maybe?: T | string }
function sum(t: R<number>): number { return typeof t === "number" ? t : sum(t.l) + sum(t.r); }
console.log(sum({ l: 1, r: { l: 2, r: 3 } }));
const b: Box<number> = { v: 1, many: [1, "a"], maybe: 3 };
const x: number | string = b.v;
b.v = "s";
b.many.push(4);
console.log(x, b.v, b.many.length, b.maybe, JSON.stringify(b));
type Tree<T> = { l: Tree<T>; r: Tree<T> } | { leaf: T };
function leaves(t: Tree<number>): number { return "leaf" in t ? t.leaf : leaves(t.l) + leaves(t.r); }
console.log(leaves({ l: { leaf: 1 }, r: { l: { leaf: 2 }, r: { leaf: 3 } } }));

// Items of a tuple field, read as the instance spells them.
type Settle<T> = { calls: [(value: T | string) => void, (reason: string) => void]; pair: [T | string, number] };
const seen: string[] = [];
const s: Settle<number> = { calls: [(v) => { seen.push(`ok ${v}`); }, (r) => { seen.push(`no ${r}`); }], pair: [4, 5] };
const { calls: [resolve, reject], pair: [first, second] } = s;
resolve(3); resolve("t"); reject("x");
s.calls[0](first);
const [, ...rest] = s.pair;
console.log(seen.join(), first, second, rest.length);
