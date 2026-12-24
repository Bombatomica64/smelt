// A bound function (`f.bind(self, ..)`) of a target known only at run time, a method, a rest.
type Two = (a: number, b: number) => number;
const log: string[] = [];
function note(n: number): number { log.push("n" + n); return n; }
function add(a: number, b = 1): number { return a + b; }
const over = (add as Two).bind(null, note(1), note(2));
console.log(over(), over.length, log.join());
class Calc { base = 10; add(a: number, b = 1): number { return this.base + a + b; } many(a: number, ...r: number[]): number { return this.base + a + r.length; } }
const calc = new Calc();
const m = calc.many.bind(calc);
console.log(m(1), m(1, 2, 3), m.length, m.name);
const m2 = calc.many.bind(calc, 1, 5);
console.log(m2(), m2(2, 3), m2.length);
function named(f: (...a: never[]) => unknown): string { return f.name + "/" + f.length; }
console.log(named(add), named(add.bind(null)), named(add.bind(null, 1)), named(calc.add.bind(calc)));
function later(f: Two): string { const g = f.bind(null, 1); return g.name + "/" + g.length + "/" + g(5); }
console.log(later(add), later((a, b) => a * b));
function later2(f: Two): string { const g = f.bind(calc, 1).bind(null, 3); return g.name + "/" + g.length + "/" + g(); }
console.log(later2(add));
const held: Two[] = [add, (a, b, ) => a - b];
console.log(held.map((f) => f.bind(null, 1)).map((f) => f.length + f.name).join("|"));
const any1: any = add.bind(null, 1);
console.log(any1.length, any1.name, any1(4));
function erased(f: Two): any { return f.bind(null, 1); }
console.log(erased(add).length, erased(add)(4));
const nums = [1, 2, 3];
function sum(...xs: number[]): number { return xs.reduce((a, b) => a + b, 0); }
const s1 = sum.bind(null, 1);
console.log(s1(2, 3), s1(...nums), s1.length, sum.bind(null)(...nums), nums.map((n) => sum.bind(null, 1, 2)(n)).join());
