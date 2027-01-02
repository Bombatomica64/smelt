// A key that is there and may be undefined.
const xs = ["a", "b"];
const f = (k: string) => ({ k, hit: xs.find((x) => x === k) });
for (const r of [f("a"), f("q")])
  console.log(
    "hit" in r,
    Object.keys(r).join(),
    JSON.stringify(r),
    r,
    r.hit ?? "none",
  );
const g = xs.map((x) => ({
  x,
  n: x === "a" ? null : 1,
  u: x === "a" ? undefined : 2,
}));
console.log(g, JSON.stringify(g), { ...g[0]! }, Object.entries(g[0]!).length);
export {};
