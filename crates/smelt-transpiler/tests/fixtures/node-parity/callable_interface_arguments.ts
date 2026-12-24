// A function passed where an interface with a call signature is asked for is that function.
interface Callback { (a: number, b: number): number }
function use(f: Callback): number { return f(1, 2); }
function maybe(f?: Callback): number { return f ? f(3, 4) : -1; }
console.log(use((a, b) => a + b), use((a) => a), maybe((a, b) => a * b), maybe());
const one: Callback = (a) => a;
console.log(use(one));
const other: (a: number, b: number) => number = one;
console.log(use(other), other(5, 6));
interface Labelled { (a: number): string; label?: string }
function labelled(f: Labelled): string { return (f.label ?? "none") + f(7); }
console.log(labelled((n) => "n" + n));
interface Chooser<T> { (items: T[]): T | undefined }
function pick<T>(items: T[], by: Chooser<T>): T | undefined { return by(items); }
console.log(pick([3, 4], (items) => items[1]), pick(["p", "q"], (items) => items[0]));
let calls = 0;
const table: Record<string, Callback> = { count: (a, b) => { calls += a + b; return calls; } };
console.log(use(table["count"]!), use(table["count"]!), calls);
