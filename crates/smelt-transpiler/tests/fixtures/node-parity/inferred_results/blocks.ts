// A callback with a block body, in an arrow and in a function expression.
const people = [
  { id: "a", age: 3 },
  { id: "b", age: 5 },
];
const count = new Map<string, number>([
  ["a", 1],
  ["b", 2],
]);
const rows = people.map((p) => {
  const n = count.get(p.id)!;
  return { p, n };
});
rows.sort((x, y) => y.n - x.n);
for (const r of rows) console.log(r.p.id, r.n);
export {};
