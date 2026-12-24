// The length of a function is the one it was created with, whatever type it is read through.
type Two = (a: number, b: number) => number;
interface Callback { (a: number, b: number): number }
interface Named { (a: string): string; label: string }

function plain(f: Two): number { return f.length; }
function maybe(f?: Two): number | undefined { return f?.length; }
function tested(f?: Two): number { return f === undefined ? -1 : f.length; }
console.log("function", plain((a) => a), plain((a, b) => a + b), plain(() => 1));
console.log("optional", maybe((a) => a), maybe(), tested((a, b) => a * b), tested());

function arity(f: Callback): number { return f.length; }
function kind(f: Callback): string { return f.length === 2 ? "two" : "other"; }
function maybeArity(f?: Callback): number | undefined { return f?.length; }
console.log("interface", arity((a, b) => a + b), arity((a) => a), kind((a, b) => a * b), kind(() => 1));
console.log("optional interface", maybeArity((a) => a), maybeArity());

function named(n: Named): string { return n.label + n.length + n("x"); }
console.log("members", named(Object.assign((a: string) => a + "!", { label: "L" })));

class Keep {
  f: Two;
  constructor(f: Two) { this.f = f; }
  arity(): number { return this.f.length; }
}
const table: Record<string, Two> = { one: (a) => a, two: (a, b) => a + b };
const list: Two[] = [() => 0, (a) => a];
console.log("stored", new Keep((a) => a).arity(), table["one"]!.length, table["two"]!.length, list[0]!.length, list[1]!.length);

function generic<T>(f: (a: T, b: T) => T): number { return f.length; }
console.log("generic", generic<number>((a, b) => a + b), generic<string>((a) => a));

const one: Two = (a) => a;
const other: Callback = one;
console.log("same function", one.length, other.length, arity(one), plain(other));
