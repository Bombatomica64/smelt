// What Number.isInteger and its kind say of values of every type, and what the
// Math functions make of an argument that is no number.
const vals: unknown[] = [1, 1.5, NaN, Infinity, "1", null, undefined, [1], 2 ** 53];
for (const v of vals) console.log(Number.isInteger(v), Number.isFinite(v), Number.isNaN(v), Number.isSafeInteger(v));
function u(n: number): number | string { return n === 0 ? "5" : n; }
function o(n: number): number | null | undefined { return n === 0 ? null : n === 1 ? undefined : n; }
function g<T>(x: T): boolean { return Number.isInteger(x); }
console.log(Number.isInteger(u(0)), Number.isInteger(u(3)), Number.isNaN(u(NaN)), Number.isSafeInteger(u(2 ** 60)));
console.log(Number.isInteger(o(0)), Number.isInteger(o(1)), Number.isInteger(o(2)), Number.isFinite(o(Infinity)));
console.log(g(1), g("1"), g(1.5), Number.isInteger(5), Number.isNaN(NaN), Number.isSafeInteger(-0), Number.isFinite("5"));
const a: any = "7";
const m: any = [3];
console.log(Math.max(a, 1), Math.min(m, 9), Math.max(a, m), Math.max(), Math.min(...[3, 2]), Math.max(1, ...[4, 9]));
const loose: any[] = ["3", [8], null];
console.log(Math.max(...loose), Math.min(...loose, 5));
console.log(isNaN(a), isFinite(a), isNaN(m), Math.round(a), Math.floor(m), Math.abs(a), Math.sqrt(m), Math.hypot(m, "4" as any), Math.pow(m, a), Math.atan2(null as any, 1), Math.imul(m, a));
console.log(Number(m), +m, m * 2, m - 1, m > 2, Number([] as any), Number([1, 2] as any), Number({} as any));
function un(x: number[] | string): number { return Number(x) + 1; }
console.log(un([4]), un("4"), un([]));
