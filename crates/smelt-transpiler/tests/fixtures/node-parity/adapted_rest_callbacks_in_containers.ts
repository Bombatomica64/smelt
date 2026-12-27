type Many = (...args: number[]) => number;
const pair = (a: number, b: number): number => a * 10 + b;
const pairs: ((a: number, b: number) => number)[] = [pair, (a, b) => a - b];
const table: Record<string, (a: number, b: number) => number> = { pair };
function all(fs: Many[]): string { return fs.map((f) => f(4, 2)).join(); }
function named(fs: Record<string, Many>): number { return fs.pair(4, 2); }
console.log(all(pairs), named(table));
const tail: ((a: number, ...more: number[]) => string)[] = [(a, ...more) => a + ":" + more.join("|")];
function texts(fs: ((...args: number[]) => string)[]): string { return fs.map((f) => f(1, 2, 3)).join(); }
console.log(texts(tail));
interface Holder { run: (a: number, b: number) => number }
interface ManyHolder { run: Many }
function run(h: ManyHolder): number { return h.run(7, 3); }
const holder: Holder = { run: pair };
console.log(run(holder));
