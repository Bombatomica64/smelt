// The same function with its result type and without it.
function pair<A, B>(a: A, b: B) {
  return { a, b };
}
function written<A, B>(a: A, b: B): { a: A; b: B } {
  return { a, b };
}
console.log(
  pair(1, "x"),
  written(1, "x"),
  JSON.stringify(pair([1], { k: true })),
  JSON.stringify(written([1], { k: true })),
);
const swap = <A, B>(p: { a: A; b: B }) => ({ b: p.b, a: p.a });
console.log(
  JSON.stringify(swap(pair(1, "x"))),
  JSON.stringify(swap(written("y", 2))),
);
function counted<T>(items: T[]) {
  return { first: items[0], count: items.length, items };
}
const held = [3, 4];
const c = counted(held);
c.items.push(5);
console.log(c, held, c.items === held);
console.log(
  pair("s", 1).a.length + pair(2, 1).a,
  pair(pair(1, 2), pair("a", "b")).b.a,
);
export {};
