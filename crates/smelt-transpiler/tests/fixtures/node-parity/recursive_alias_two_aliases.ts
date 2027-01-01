type A = number | A[];
type B = number | string | B[];
const a: A = [1, [2, [3]]];
const b: B = a;
const total = (v: B): number => (typeof v === "number" ? v : typeof v === "string" ? v.length : v.reduce((s: number, x) => s + total(x), 0));
console.log(total(b), b, total(["ab", a]));
function wrap<T>(v: T): T[] { return [v]; }
function first<T>(v: T[] | T, other: T): T { return Array.isArray(v) ? v[0] : other; }
console.log(wrap(a), wrap<B>(a), total(wrap<B>(b)));
console.log(first<B>([b], "q"));
function pick(v: number): A;
function pick(v: string): B;
function pick(v: number | string): A | B { return typeof v === "number" ? [v] : [v, [v]]; }
console.log(pick(1), pick("x"));
const same = (x: A, y: B) => x === y;
console.log(same(1, 1), same(1, "1"), same(a, b));
const c = Math.abs(-1) > 0 ? a : b;
console.log(c);
const all: (A | B)[] = [a, b, "z"];
console.log(all.length, all);
