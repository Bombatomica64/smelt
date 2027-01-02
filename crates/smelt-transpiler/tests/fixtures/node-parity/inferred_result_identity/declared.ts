// A record beside a value of a declared type with its properties.
interface AB {
  b: string;
  a: number;
}
interface Q {
  id: string;
  o?: string;
  n: number;
}
type Al = { b: string; a: number };
const named: AB = { b: "b", a: 1 };
function g(c: boolean) {
  if (c) return { a: 2, b: "two" };
  return named;
}
console.log(
  JSON.stringify(g(true)),
  JSON.stringify(g(false)),
  g(false) === named,
);
const al: Al = { b: "b", a: 1 };
function j(c: boolean) {
  return c ? { a: 3, b: "x" } : al;
}
console.log(JSON.stringify(j(true)), JSON.stringify(j(false)), j(false) === al);
const rows = [1].map((n) => ({ all: [named, { a: n, b: "new" }], n }));
console.log(JSON.stringify(rows), rows[0]!.all[0] === named);
rows[0]!.all[0]!.a = 50;
console.log(named.a);
const q: Q = { id: "q", n: 1 };
function h(c: boolean) {
  const turned = { ...q, o: "set" };
  return c ? turned : { id: "x", o: "y", n: 2 };
}
console.log(JSON.stringify(h(true)), JSON.stringify(h(false)));
function i(c: boolean) {
  const turned = { ...q, o: "set" };
  if (c) return { id: "x", o: "y", n: 2 };
  return turned;
}
console.log(JSON.stringify(i(true)), JSON.stringify(i(false)));
const nul = [1, 2].map((n) => ({ row: n > 1 ? null : { a: n, b: "x" }, n }));
console.log(JSON.stringify(nul));
export {};
