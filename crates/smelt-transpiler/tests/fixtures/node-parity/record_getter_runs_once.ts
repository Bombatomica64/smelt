// A getter an untyped record holds runs once for each read the source writes.
let runs = 0;
const d: Record<string, unknown> = { get x() { runs++; return runs > 1 ? 5 : 0; }, y: 1 };
const u: any = d;
const key = "x";
console.log(d.x || 100, runs);
console.log(d.x || 100, runs);
console.log(u.x || 100, runs);
console.log(u[key] || 100, d[key] || 100, runs);
console.log(d.x ? "yes" : "no", runs, d["x"] ?? 3, runs);
console.log(typeof d.x === "number" ? d.x : "none", runs);
console.log(runs, d.x, runs);
const given = (v: unknown, r: Record<string, unknown>): unknown => v ?? r.x;
console.log(given(1, d), runs, given(undefined, d), runs);
const isZero = (r: Record<string, unknown>): boolean => !r.x && r.y === 1;
console.log(isZero(d), runs);
export {};
