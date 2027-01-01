// An object in one branch has its keys in another order than in the other.
const c = [1, 2, 3].map((n) => (n > 2 ? { a: n, b: "x" } : { b: "y", a: n }));
console.log(c, JSON.stringify(c));
function v(n: number) {
  const o = { b: "o", a: n };
  return n > 1 ? { a: n, b: "x" } : o;
}
console.log(v(1), v(2));
const nest = [1, 2].map((n) => ({
  n,
  in: n > 1 ? { p: 1, q: "q" } : { q: "r", p: 2 },
}));
console.log(JSON.stringify(nest));
const num = [1].map((n) => ({ b: n, 2: "two", 1: "one" }));
console.log(JSON.stringify(num), num);
const list = (n: number) => [
  { a: n, b: "1" },
  { b: "2", a: n },
];
console.log(JSON.stringify(list(1)));
export {};
