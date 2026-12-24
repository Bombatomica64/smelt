// A write through an arm of a recursive alias lands in the object that was put there.
type Pair<T> = { l: R<T>; r: R<T> };
type R<T> = T | Pair<T>;
const low: Pair<number> = { l: 1, r: 2 };
const mid: Pair<number> = { l: low, r: 3 };
const top: R<number> = { l: mid, r: 4 };
function sum(t: R<number>): number { return typeof t === "number" ? t : sum(t.l) + sum(t.r); }
if (typeof top !== "number" && typeof top.l !== "number") {
  top.l.r = 30;
  if (typeof top.l.l !== "number") { top.l.l.l = 10; top.l.l.r = { l: 5, r: 6 }; }
}
console.log(mid.r, low.l, JSON.stringify(low), sum(top));
function deepen(t: R<number>): void { if (typeof t !== "number") { deepen(t.l); t.r = 0; } }
deepen(top);
console.log(JSON.stringify(top), JSON.stringify(mid), JSON.stringify(low), sum(top));
const words: R<string> = { l: "a", r: { l: "b", r: "c" } };
function join(t: R<string>): string { return typeof t === "string" ? t : join(t.l) + join(t.r); }
if (typeof words !== "string" && typeof words.r !== "string") { words.r.l = "z"; const inner = words.r; inner.r = "y"; }
console.log(join(words), JSON.stringify(words));
export {};

// Written through the alias, two objects down.
type Nest = { k: "leaf"; v: number } | { k: "in"; o: Nest };
function depth(nest: Nest): number { return nest.k === "leaf" ? nest.v : depth(nest.o) + 1; }
const leaf: Nest = { k: "leaf", v: 4 };
const nest: Nest = { k: "in", o: { k: "in", o: leaf } };
console.log(depth(nest));
if (nest.k === "in" && nest.o.k === "in" && nest.o.o.k === "leaf") { nest.o.o.v = 7; }
console.log(depth(nest), JSON.stringify(leaf));
