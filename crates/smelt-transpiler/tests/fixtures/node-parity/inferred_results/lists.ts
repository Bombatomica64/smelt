// Callbacks of the other methods that build lists.
const t = [1, 2, 3].reduce(
  (acc, n) => ({ sum: acc.sum + n, text: acc.text + n }),
  { sum: 0, text: "" },
);
console.log(t, t.sum + 1);
const e = Object.entries({ a: 1, b: 2 }).map(([key, value]) => ({
  key,
  value,
}));
console.log(e);
const fl = [1, 2].flatMap((n) => [
  { n, s: "a" },
  { n, s: "b" },
]);
console.log(fl.length, fl[3]);
const from = Array.from({ length: 2 }, (_, i) => ({ i, name: "n" + i }));
console.log(from);
const g: Record<string, { n: number; s: string }[]> = {};
for (const x of fl) (g[x.s] ??= []).push(x);
g["a"]![0]!.n = 50;
console.log(fl[0]!.n, JSON.stringify(g));
const n2 = [1].map((n) => ({ o: { p: n, q: [{ r: "r" }] }, n }));
n2[0]!.o.q.push({ r: "s" });
console.log(JSON.stringify(n2), n2[0]!.o.q[1]!.r);
export {};
