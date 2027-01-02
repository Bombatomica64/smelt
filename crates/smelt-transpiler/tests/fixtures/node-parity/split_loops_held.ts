// Loops marked `@parallel` over lists that have other names: in an object, in a list of lists, in a variable of the
// module, in a walk around the loop, and as a value of another type. None may stop with a list that is in use.
// Then loops whose head or turn does more than count.
class Box { xs: number[] = []; out: number[] = []; }
const table: number[] = [1, 2, 3];
let late: number[] = [0];
const n = 200000;
function fill(n: number): number[] { const z: number[] = []; for (let i = 0; i < n; i++) z.push(i % 7); return z; }
function sum(xs: number[]): number { let s = 0; for (const x of xs) s = (s * 31 + x) % 1000003; return s; }
table.push(4);
late = fill(n);
function byLate(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) out[i] = xs[i] + late[i] + table[3];
}
function intoLate(xs: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) late[i] = xs[i] * 2;
}
function fields(box: Box, other: Box): number {
  const a = box.xs, out = other.out;
  let k = 0;
  // @parallel
  for (let i = 0; i < a.length; i++) { out[i] = a[i] + 1; if (a[i] > 3) k++; }
  return k;
}
function direct(box: Box, other: Box): void {
  // @parallel
  for (let i = 0; i < box.xs.length; i++) other.out[i] = box.xs[i] + 1;
}
function rows(grid: number[][]): void {
  const from = grid[0], to = grid[1];
  // @parallel
  for (let i = 0; i < from.length; i++) to[i] = from[i] + 1;
  // @parallel
  for (let i = 0; i < grid[0].length; i++) grid[1][i] = grid[0][i] + 1;
}
function three(xs: number[], a: number[], b: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) { a[i] = xs[i] + 1; if (xs[i] > 4) b[i] = xs[i] + 2; }
}
function inner(xs: number[], out: number[], by: number): number {
  let k = 0;
  // @parallel
  for (let i = 0; i < xs.length; i++) { out[i] = xs[i] - by; if (xs[i] > by) k++; }
  return k;
}
function around(walked: number[], xs: number[], out: number[]): number {
  let s = 0;
  for (const r of walked) {
    // @parallel
    for (let i = 0; i < xs.length; i++) out[i] = xs[i] + r;
    s += out[5] + walked.length;
  }
  walked.forEach((r, at) => { if (at < 3) s += inner(xs, out, r); });
  return s;
}
function second(out: number[]): void {
  // @parallel
  for (let i = 0, k = 5; i < out.length; i++, k += 2) out[i] = k;
}
const xs = fill(n);
const out = fill(n);
byLate(xs, out); console.log("late", sum(out));
byLate(late, late); intoLate(late); console.log("late to itself", sum(late));
const box = new Box(); box.xs = xs; box.out = out;
const twin = new Box(); twin.xs = xs; twin.out = xs;
console.log("fields", fields(box, box), sum(out), fields(box, twin), sum(xs));
direct(box, box); direct(twin, twin); console.log("direct", sum(out), sum(xs));
rows([xs, out]); rows([xs, xs]); console.log("rows", sum(out), sum(xs));
three(xs, out, out); three(xs, xs, out); three(xs, out, xs); console.log("three", sum(out), sum(xs));
const few = [1, 2, 3];
console.log("around", around(few, xs, out), sum(out), around(xs.slice(0, 3), xs, xs), sum(xs));
console.log("around itself", around(few, fill(3), few), few.join());
second(out); console.log("second", sum(out), out[n - 1]);
const loose: unknown = out;
function change(v: unknown): void { if (Array.isArray(v)) v[0] = 77; }
change(loose);
console.log("loose", inner(out, xs, 3), sum(xs), inner(xs, loose as number[], 2), sum(out), (loose as number[])[0]);
function copy(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length - 1; i++) out[i] = xs[i + 1] * 2;
}
// Should a list and its view at a wider type ever share one storage, `smelt_is_unlinked` has to know it.
const one = fill(n), wide: unknown[] = one;
const again = wide as number[];
copy(one, again); console.log("unknown", sum(one), sum(again));
function before(xs: number[], n: number): number {
  let i = -1, s = 0;
  // @parallel
  while (++i < n) s += Math.floor(xs[i]);
  return s * 10 + i % 10;
}
function counted(xs: number[]): number {
  let count = 0, s = 0;
  // @parallel
  for (let i = 0; count += 1, i < xs.length; i++) s += Math.floor(xs[i]);
  return s * 7 + count;
}
function valued(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0, len = 0; len = xs.length, i < len; i++) out[i] = len;
}
function early(xs: number[]): number {
  let i = 0, s = 0;
  // @parallel
  while (i < xs.length) { i++; s += i * 2; }
  return s;
}
function shifted(xs: number[], out: number[]): void {
  let i = 0;
  // @parallel
  while (i < xs.length - 1) { const own = xs[i]; i++; out[i] = own; }
}
function records(xs: number[]): number {
  let best = -1, n = 0;
  // @parallel
  for (let i = 0; i < xs.length; i++) if (xs[i] > best) { best = xs[i]; n++; }
  return n * 10000 + best;
}
for (const size of [3, n]) {
  const xs = fill(size), out = fill(size);
  console.log("head", before(xs, size), counted(xs), early(xs), records(xs));
  valued(xs, out); console.log("valued", sum(out)); shifted(xs, out); console.log("shifted", sum(out));
}
export {};
