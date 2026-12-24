// `x instanceof Object` and `x instanceof Function`: the roots every object and function share.
class A { x = 1; }
interface Rec { a: number }
const a = new A();
const r: Rec = { a: 1 };
const f = (n: number): number => n;
const u: string | A = Math.random() < 2 ? a : "s";
console.log(a instanceof Object, r instanceof Object, [1] instanceof Object, f instanceof Object, new Map() instanceof Object, new Date(0) instanceof Object, /a/ instanceof Object);
console.log(f instanceof Function, A instanceof Function, a instanceof Function);
console.log(u instanceof Object);
function un(v: unknown): string { return `${v instanceof Object} ${v instanceof Function}`; }
console.log(un(1), un("s"), un(null), un(undefined), un({}), un([]), un(f), un(a), un(Object.create(null)), un(new Map()));
function nar(v: string | (() => number)): string { return v instanceof Function ? String(v()) : v; }
console.log(nar("x"), nar(() => 3));
function opt(v?: A): boolean { return v instanceof Object; }
console.log(opt(), opt(a));
function gen<T>(v: T): string { return `${v instanceof Object} ${v instanceof Function}`; }
console.log(gen(1), gen("s"), gen([1]), gen(f), gen(a), gen<number | undefined>(undefined));
interface Callable { (n: number): number; tag: string }
const c: Callable = Object.assign((n: number) => n + 1, { tag: "t" });
console.log(c instanceof Function, c instanceof Object);
const boxed: unknown = new Number(3);
console.log(boxed instanceof Object, Object.create(Object.create(null)) instanceof Object, Promise.resolve(1) instanceof Object, (function* () { yield 1; })() instanceof Object);
type Val = number | string | number[] | Map<string, number> | ((n: number) => number) | null;
function kinds(v: Val): string { return v instanceof Function ? "function " + v(1) : v instanceof Object ? "object" : "primitive"; }
console.log([1, "s", [1], new Map<string, number>(), f, null].map((v) => kinds(v)).join());
let calls = 0;
function next(): object { calls += 1; return {}; }
console.log(next() instanceof Object, next() instanceof Function, calls);
const e = new Error("x");
console.log(e instanceof Object, e instanceof Function, Date instanceof Function, Math.max instanceof Function, (Symbol("s") as unknown) instanceof Object);
