// Two instantiations of one recursive alias are two types of one declaration.
type E<T> = { k: "n"; v: T } | { k: "g"; o: E<T> };
type Tree<T> = { l: Tree<T>; r: Tree<T> } | { leaf: T; note: string };

function depth(e: E<number>): number {
  return e.k === "n" ? e.v : 1 + depth(e.o);
}
function text(e: E<string>): string {
  return e.k === "n" ? e.v : `<${text(e.o)}>`;
}
function sum(t: Tree<number>): number {
  return "leaf" in t ? t.leaf : sum(t.l) + sum(t.r);
}

const n: E<number> = { k: "g", o: { k: "g", o: { k: "n", v: 3 } } };
const s: E<string> = { k: "g", o: { k: "n", v: "x" } };
console.log(depth(n), text(s), JSON.stringify(n), JSON.stringify(s));
if (n.k === "g" && n.o.k === "g") {
  const held = n.o;
  held.o = { k: "n", v: 10 };
  console.log(depth(n), n.o === held);
}
console.log(sum({ l: { leaf: 1, note: "a" }, r: { l: { leaf: 2, note: "b" }, r: { leaf: 3, note: "c" } } }));
