// Functions with a promise or a generator.
async function f(n: number) {
  await null;
  return { n, s: "s" + n };
}
const a = await f(1);
a.n++;
console.log(
  a,
  JSON.stringify(await Promise.all([1, 2].map(async (n) => ({ n, t: "t" })))),
);
function* gen() {
  for (const n of [1, 2]) yield { n, s: "g" + n };
}
for (const g of gen()) console.log(g.n, g.s);
const p = Promise.resolve(3).then((n) => ({ n, u: "u" }));
console.log((await p).u);
export {};
