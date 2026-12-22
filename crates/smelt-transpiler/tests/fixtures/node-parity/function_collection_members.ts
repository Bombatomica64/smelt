// Functions as `Set` members and `Map` keys: membership is the function's
// identity, as `===` sees it.
type AnyFn = (...args: number[]) => number;

const g: AnyFn = (...a) => a.length;
const h: AnyFn = (...a) => a.length + 1;
const s = new Set<AnyFn>([g, g]);
console.log(s.size, s.has(g), s.has(h));
s.add(h);
s.add(g);
console.log(s.size, s.has(h));
s.delete(g);
console.log(s.size, s.has(g), s.has(h));

const m = new Map<AnyFn, string>([[g, "g"]]);
m.set(h, "h");
m.set(g, "g2");
console.log(m.size, m.get(g), m.get(h));
m.delete(h);
console.log(m.size, m.has(h), [...m.values()].join(","));

// Declared functions: each name is one function, however often it is read.
function inc(x: number): number {
  return x + 1;
}
function dec(x: number): number {
  return x - 1;
}
const ops = new Set<(x: number) => number>([inc, dec, inc]);
let total = 0;
for (const op of ops) {
  total = op(total * 10);
}
console.log(ops.size, ops.has(inc), total);

// Closures made in a loop are distinct functions.
const made: AnyFn[] = [];
for (let i = 0; i < 3; i++) {
  made.push((...a) => a.length + i);
}
const distinct = new Set<AnyFn>(made);
distinct.add(made[1]);
console.log(distinct.size, distinct.has(made[2]));

// Near miss: a `Set<number>` keeps SameValueZero.
const numbers = new Set<number>([1, 1, NaN, NaN, 0, -0]);
console.log(numbers.size, numbers.has(NaN));
