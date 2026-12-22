// Arrows held at a rest signature and called directly with fewer or more
// arguments than they name, and an arrow whose own rest follows the
// signature's rest.
type AnyFn = (...args: number[]) => number;

const pair: AnyFn = (a, b) => a * 10 + b;
console.log(pair(1), pair(1, 2));

const probe: AnyFn = (a, b) => (b === undefined ? -a : a + b);
console.log(probe(3), probe(3, 4));

const show: AnyFn = (a, b) => {
  console.log("show", a, b);
  return a;
};
show(5);

// More arguments than parameters: the surplus goes, the first stay.
const first: AnyFn = (a) => a;
console.log(first(4, 5, 6));

// Near misses: an optional and a defaulted parameter, and a full call.
const maybe: AnyFn = (a, b?) => (b ?? 100) + a;
const fallback: AnyFn = (a, b = 7) => a + b;
console.log(maybe(1), maybe(1, 2), fallback(1), fallback(1, 2));

// The arrow's own rest collects the rest of the signature's list.
const own: AnyFn = (a, ...more) => a + more.length * 100 + (more[0] ?? 0);
console.log(own(1), own(1, 2, 3));
const sum: AnyFn = (start, ...others) => others.reduce((total, x) => total + x, start);
console.log(sum(1), sum(1, 2, 3, 4));
const doubled: AnyFn = (_a, ...more) => more.map((x) => x * 2).join("").length;
console.log(doubled(0, 5, 50));
