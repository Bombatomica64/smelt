interface S { size: number; note?: string; limit: number | null; id: string | number }
const s: S = { size: 1, limit: 41, id: 7 };
function apply(target: S, change: Partial<S>): void {
  for (const key in change) console.log(key);
  console.log(Object.keys(change).length, "limit" in change, change.limit === undefined);
}
apply(s, { size: 99, note: "patched" });
apply(s, { limit: null, id: "x" });
const p: Partial<S> = { limit: null };
console.log(p, p.limit, p.size);
const q: Partial<S> = {};
console.log(q, q.limit, "limit" in q);
q.limit = 5; console.log(q, q.limit + 1);
interface O { a?: string | null; b?: number }
const r: Required<O> = { a: null, b: 1 };
console.log(r, r.a === null, r.b + 1);
console.log(JSON.stringify({ ...s, ...p }), JSON.stringify(q));
interface Limits { only: number | null; limit?: number | null; may?: number }
const nn: Limits = { only: null };
nn.limit = 5; nn.only = 6; nn.may = 7;
console.log(nn.limit + 1, nn.only + 1, nn.may + 1, nn.limit * nn.only);
nn.limit += 2; nn.only++;
console.log(nn);
function f(p: Limits): number { if (p.limit && p.only !== null) { return p.limit + p.only; } return 0; }
console.log(f(nn));
let x: number | null | undefined = nn.limit;
if (x != null) console.log(x - 1, -x);
x = 4;
console.log(x + 1);
// A call can clear a field the checker still takes for a number: `null` counts
// as 0, `undefined` as NaN.
function clear(): void { nn.limit = null; nn.may = undefined; }
nn.limit = 5; nn.may = 7;
clear();
console.log(nn.limit + 1, nn.may + 1, nn.limit * 2);
nn.limit = 5;
function drop(): void { nn.limit = undefined; }
drop();
console.log(nn.limit + 1);
