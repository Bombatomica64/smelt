// Loops marked `@parallel` whose numbers are awkward: sums that round, a start that is not whole, terms of
// no number, lists that are too short or the same, functions that get a list, a `try` around the loop.
export function hits(n: number, k: number): number {
  let sum = 0;
  // @parallel
  for (let i = 0; i < n; i++) { if ((i * 7) % 13 < k) sum += i; }
  return sum;
}
export function grow(xs: number[], by: number, start: number): number {
  let sum = start;
  // @parallel
  for (let i = 0; i < xs.length; i++) sum += Math.floor(xs[i] * by);
  return sum;
}
export function less(xs: number[]): number {
  let sum = 5;
  // @parallel
  for (let i = 3; i < xs.length; i++) sum -= Math.ceil(xs[i] / 3);
  return sum;
}
export function back(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) out[i] = xs[xs.length - 1 - i] + 1;
}
export function next(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) out[i] = xs[i + 1] * 2;
}
export function two(xs: number[], a: number[], b: boolean[]): number {
  let n = 0;
  // @parallel
  for (let i = 0; i < xs.length; i++) { a[i] = Math.sqrt(xs[i]); b[i] = xs[i] > 50; if (xs[i] === 7) n++; }
  return n;
}
export function some(xs: number[], over: number, start: number, by: number): number {
  let sum = start;
  // @parallel
  for (let i = 0; i < xs.length; i++) if (xs[i] > over) sum -= Math.floor(xs[i] * by);
  return sum;
}
export function both(xs: number[], over: number, start: number): number {
  let sum = start;
  // @parallel
  for (let i = 0; i < xs.length; i++) { if (xs[i] > over) sum += Math.floor(xs[i] * 3e9); else sum -= Math.ceil(xs[i] * 1e9); }
  return sum;
}
function mixed(xs: number[]): number {
  let h = 0;
  for (let i = 0; i < xs.length; i++) h = (h * 31 + xs[i]) % 1000003;
  return h;
}
const n = 300000;
const xs: number[] = [];
for (let i = 0; i < n; i++) xs.push((i * 7919) % 101);
const zeros = (k: number): number[] => { const z: number[] = []; for (let i = 0; i < k; i++) z.push(0); return z; };
console.log("hits", hits(n, 5), hits(n + 0.5, 5), hits(0, 5), hits(20, 5));
console.log("exact", grow(xs, 3.7, 0), grow(xs, 3.7, 0.1), grow(xs, -2.5, -0));
console.log("rounds", grow(xs, 1e12 / 7, 0), grow(xs, 1e300, 0), grow(xs, NaN, 0), grow(xs, Infinity, 1));
console.log("edge", grow(xs, 1, 9007199254740000), grow(xs, 1, -9007199254740991));
console.log("less", less(xs), less([1, 2]), less([]));
const out = zeros(n);
back(xs, out); console.log("back", mixed(out), out[0], out[n - 1]);
next(xs, out); console.log("next", mixed(out.slice(0, n - 1)), out[n - 2], out[n - 1]);
const short = zeros(1000);
back(xs, short); console.log("short", short.length, mixed(short));
const own = xs.slice();
back(own, own); console.log("own", mixed(own), own[0], own[n - 1]);
const flags: boolean[] = [];
for (let i = 0; i < n; i++) flags.push(false);
console.log("two", two(xs, out, flags), out[n - 1], flags.filter((f) => f).length);
console.log("some", some(xs, 50, 3, 2.5), some(xs, 50, 0.3, 2.5), some(xs, 1000, -0, 1), Object.is(some(xs, 1000, -0, 1), -0));
console.log("past", some(xs, 50, 0, 1e11 / 7), some(xs, 50, 9007199254740992, 1), some(xs, 90, 1, NaN));
console.log("both", both(xs, 50, 0), both(xs, 99, 0.5), both(xs, 20, -7));
console.log("zero", Object.is(grow([], 1, -0), -0));
function half(x: number, by: number): number { return x > by ? x / 2 : x + by; }
function at(ws: number[], i: number): number { return i < ws.length ? ws[i] * 2 : half(i, 7); }
function window(ws: number[], vs: number[], i: number): number {
  let s = 0;
  for (let k = i; k < i + 5 && k < ws.length; k++) s += at(ws, k) - vs[k];
  return s;
}
function sure(x: number): number { if (x > 1e9) throw new Error("large"); return x; }
export function calls(xs: number[], out: number[], by: number): number {
  let n = 0;
  // @parallel
  for (let i = 0; i < xs.length; i++) { out[i] = half(xs[i], by); if (at(xs, i) > by) n++; }
  return n;
}
export function windows(xs: number[], out: number[]): void {
  // @parallel
  for (let i = 0; i < xs.length; i++) out[i] = window(xs, xs, i);
}
export function guarded(xs: number[], top: number): number {
  let n = 0;
  try {
    // @parallel
    for (let i = 0; i < xs.length; i++) { if (half(xs[i], 3) > 20) n += Math.floor(half(i, 2)); }
    sure(top);
  } catch (e) { return -n; }
  return n;
}
export function few(xs: number[], ws: number[]): number {
  let n = 0;
  // @parallel
  for (let i = 0; i < ws.length; i++) n += Math.floor(window(xs, xs, ws[i]));
  return n;
}
console.log("calls", calls(xs, out, 9), mixed(out), at(xs, 3));
windows(xs, out); console.log("windows", mixed(out), out[n - 1]);
console.log("guarded", guarded(xs, 1), guarded(xs, 1e10), guarded([50], 2));
console.log("few", few(xs, [1, 2, 3]), few(xs, xs), few(xs, []));
function most(xs: number[], start: number): number[] {
  let max = start, min = start, first = start, last = start, low = start, under = start, found = false, code = 5, n = 0;
  // @parallel
  for (let i = 0; i < xs.length; i++) {
    max = Math.max(max, xs[i]); min = Math.min(xs[i], min);
    if (xs[i] > first) first = xs[i];
    if (xs[i] >= last) last = xs[i];
    if (low > xs[i]) low = xs[i];
    if (under >= xs[i]) under = xs[i];
    if (xs[i] === 100) found = true;
    if (xs[i] > 2000) code = -1;
    n += Math.floor(xs[i] * 0.5);
  }
  return [max, min, first, last, low, under, found ? 1 : 0, code, n];
}
const show = (xs: number[]): string => xs.map((x) => Object.is(x, -0) ? "-0" : String(x)).join(" ");
const zero = xs.map((_, i) => i % 3 === 1 ? -0 : 0), odd = xs.map((x, i) => i === 250000 ? NaN : x - 50.5);
console.log("most", show(most(xs, 0)), "|", show(most(xs, 5000)), "|", show(most(xs, NaN)));
console.log("odd", show(most(odd, 3)), "|", show(most(xs.map(() => NaN), 1)), "|", show(most(xs.map(() => -Infinity), -Infinity)));
console.log("zeros", show(most(zero, 0)), "|", show(most(zero, -0)), "|", show(most(zero.slice(1), -0)));
console.log("rounded", show(most(xs.map((x) => x * 1e13 / 7), 4)));
