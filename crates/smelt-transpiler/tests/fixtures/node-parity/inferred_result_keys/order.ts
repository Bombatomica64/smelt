// Each value keeps the order its own keys were written in.
function f(n: number) {
  if (n > 1) return { a: n, b: "x" };
  return { b: "y", a: n };
}
console.log(
  JSON.stringify(f(1)),
  JSON.stringify(f(2)),
  Object.keys(f(1)).join(),
  Object.keys(f(2)).join(),
);
console.log(f(1), f(2));
const g = [1, 2].map((n) => ({ b: "k" + n, a: n }));
console.log(g, JSON.stringify(g));
for (const k in g[0]) console.log(k);
const h = [1, 2].map((n) => ({ a: n, b: "k" + n }));
console.log(JSON.stringify(h), JSON.stringify([...g, ...h]));
export {};
