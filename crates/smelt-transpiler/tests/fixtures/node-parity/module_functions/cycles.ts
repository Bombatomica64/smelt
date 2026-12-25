// Arrows that call each other, called from literals and callbacks above them.
const a = (n: number): string => (n === 0 ? "a" : b(n - 1));
const b = (n: number): string => (n === 0 ? "b" : c(n - 1));
const c = (n: number): string => (n === 0 ? "c" : a(n - 1));
console.log(a(4), b(4), c(4));
const table = { run: (n: number): string => later(n), list: [(n: number): string => later(n + 1)] };
const viaCallback = (xs: number[]): string => xs.map((x) => later(x)).join();
let calls = 0;
const later = (n: number): string => { calls += 1; return `later ${n}`; };
console.log(table.run(1), table.list[0]!(1), viaCallback([1, 2]), calls);
const wrap = <T>(x: T, n: number): T[] => (n === 0 ? [x] : unwrap(x, n - 1));
const unwrap = <T>(x: T, n: number): T[] => (n === 0 ? [] : wrap(x, n - 1));
console.log(wrap("x", 2), wrap(3, 1));
export {};
