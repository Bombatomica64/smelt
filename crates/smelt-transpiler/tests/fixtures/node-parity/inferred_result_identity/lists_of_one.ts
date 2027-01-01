// One object in a list, a Set and a Map, and after a sort.
const rows = [3, 1, 2].map((n) => ({ n, t: "t" + n }));
const first = rows[0]!;
const set = new Set(rows);
const seen = new Map(rows.map((r) => [r, r.n] as const));
const sorted = [...rows].sort((x, y) => x.n - y.n);
sorted[2]!.t = "changed";
console.log(
  first.t,
  sorted[2] === first,
  set.has(sorted[0]!),
  seen.get(first),
  rows.indexOf(first),
  rows.includes(sorted[1]!),
);
const byN = new Map(rows.map((r) => [r.n, r] as const));
byN.get(1)!.t = "via map";
console.log(JSON.stringify(rows));
rows.sort((x, y) => x.n - y.n);
rows[0]!.n = 10;
console.log(first.n, JSON.stringify([...set]));
function mk() {
  const o = { v: 1, w: "w" };
  keep.push(o);
  return o;
}
const keep: { v: number; w: string }[] = [];
const m = mk();
m.v = 7;
console.log(keep[0]!.v, keep[0] === m);
const u: unknown = first;
const back = u as { n: number; t: string };
back.t = "u";
console.log(first.t, back === first);
const anyArr: any[] = rows;
anyArr[1].t = "any";
console.log(rows[1]!.t, set.has(anyArr[1]));
let last = rows[0]!;
for (const r of rows) {
  if (r.n > last.n) last = r;
}
last.t = "max";
console.log(
  rows.find((r) => r.t === "max")?.n,
  rows.filter((r) => r === last).length,
);
export {};
