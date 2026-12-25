// Loops that write an existing variable, a field, an element or a pattern.
export {};
let k = "";
let v = 0;
for ([k, v] of new Map([
  ["a", 1],
  ["b", 2],
]))
  console.log(k, v);
console.log(k, v);
for (k of ["p", "q"]) {
}
console.log(k);
const o = { last: 0, list: [0] };
for (o.last of [3, 4]) o.list.push(o.last);
console.log(o.last, o.list.join());
for (o.list[0] of new Set([7, 8])) {
}
console.log(o.list.join());
function* gen(): Generator<{ n: number; t?: string }> {
  yield { n: 1 };
  yield { n: 2, t: "two" };
}
let n = 0;
let t = "";
for ({ n, t = "-" } of gen()) console.log(n, t);
for (k in { x: 1, y: 2 }) {
}
console.log(k);
const seen: (() => number)[] = [];
for (v of [1, 2, 3]) seen.push(() => v);
console.log(seen.map((f) => f()).join());
let first = 0;
let others: number[] = [];
[first, ...others] = new Set([4, 5, 6]);
console.log(first, others.join());
function* two(): Generator<number> {
  yield 1;
  yield 2;
  yield 3;
}
[first, n] = two();
console.log(first, n);
let s = "";
let u = "";
[s, u] = "hi";
console.log(s, u);
