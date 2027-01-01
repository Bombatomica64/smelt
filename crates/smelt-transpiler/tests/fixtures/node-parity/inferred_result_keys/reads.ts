// Keys read by name, with in, by a walk, and through a copy.
const rows = [1, 2].map((n) => ({ a: n, b: "k" + n }));
for (const r of rows) {
  for (const k of ["a", "b", "c"])
    console.log(k, (r as any)[k], k in r, Object.hasOwn(r, k));
  for (const [k, v] of Object.entries(r)) console.log(k, v);
}
const copy = { ...rows[0]!, extra: 1 };
console.log(copy, JSON.stringify(copy), copy.a);
const { a, ...rest } = rows[1]!;
console.log(a, rest);
type K = "a" | "b";
function get(r: { a: number; b: string }, k: K) {
  return r[k];
}
console.log(get(rows[0]!, "a"), get(rows[0]!, "b"));
const frozen = Object.freeze(rows[0]!);
try {
  (frozen as any).a = 9;
} catch (e) {
  console.log((e as Error).name);
}
console.log(rows[0]!.a, structuredClone(rows[1]!));
export {};
