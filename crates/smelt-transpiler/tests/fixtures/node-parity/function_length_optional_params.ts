// `Function.length` (ECMA-262 `FunctionLength`) counts the formal parameters
// before the first one with an initializer or the rest parameter. A
// TypeScript optional parameter (`b?`) is an ordinary formal parameter at run
// time, so it counts; calls may still omit it.

// Declarations, defaults, rest, arrows and function expressions.
function f(a: number, b?: number): number { return a + (b ?? 0); }
function g(a: number, b = 2, c?: number): number { return a + b + (c ?? 0); }
const h = (a: number, b?: string, ...rest: number[]): number => a + rest.length + (b ? 1 : 0);
const fe = function (a: number, b?: number): number { return a + (b ?? 0); };
console.log(f.length, g.length, h.length, fe.length);

// Read through an erased-rest parameter.
function arity(fn: (...args: never[]) => unknown): number { return fn.length; }
console.log(arity(f), arity(g), arity(h), arity(fe));

// Methods, constructors (the class value's length) and overloads (the
// implementation's own parameters).
class C {
  v: number;
  constructor(a: number, b?: number) { this.v = a + (b ?? 0); }
  m(a: number, b?: number, c = 3): number { return a + (b ?? 0) + c; }
  static s(a: string, b?: string): string { return a + (b ?? ""); }
}
class D {
  v: number;
  constructor(a: number, b = 1, c?: number) { this.v = a + b + (c ?? 0); }
}
class E {}
function over(a: string): string;
function over(a: string, b: number): string;
function over(a: string, b?: number, c?: boolean): string { return a + (b ?? 0) + String(c ?? false); }
const k = new C(1);
console.log(C.length, D.length, E.length, k.m.length, C.s.length, over.length, arity(k.m));

// An object-literal method and closures read through a record, a list, a map
// and a parameter, whose signature makes a parameter optional that the
// closure declares as required (`(a, b) =>` in a `(a, b?) => number` slot).
type Opt = (a: number, b?: number) => number;
const obj = { meth(a: number, b?: number): number { return a + (b ?? 0); } };
const cbs: Opt[] = [(a, b) => a + (b ?? 0), (a) => a, f];
const byName = new Map<string, Opt>();
byName.set("f", f);
byName.set("g", (a) => a);
function apply(fn: Opt): number { return fn.length * 100 + fn(1); }
console.log(obj.meth.length, cbs.map((fn) => fn.length).join(","), byName.get("f")!.length, byName.get("g")!.length);
console.log(apply(f), apply((a, b) => a + (b ?? 5)), apply((a) => a));

// `bind` subtracts the bound arguments from the target's length.
const bound = f.bind(null, 1);
console.log(bound.length, bound(2));

// Near-misses: calls still omit optional and defaulted arguments.
console.log(f(1), g(1), h(1), over("x"), k.m(1), C.s("a"), new D(1).v, new C(4).v);
