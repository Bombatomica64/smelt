// `f.length` is a property of the function value, fixed when it is created:
// the parameters before the first default or rest one. Passing or storing the
// value under any static type never changes it.
type AnyFn = (...args: never) => unknown;
type Num2 = (a: number, b?: number) => number;

function two<T, S extends T>(items: readonly T[], test: (v: T) => v is S): S[] {
  return items.filter(test);
}
const arrow = <T,>(a: T, b: T, c: T): T[] => [a, b, c];
function plain(a: number, b = 2, ...rest: number[]): number {
  return a + b + rest.length;
}
async function later(a: number, b: number): Promise<number> {
  return a + b;
}
const one = (x: number): number => x;
class K {
  m(a: number, b: number): number {
    return a + b;
  }
  static s(a: number): number {
    return a;
  }
}

// Through an erased-rest parameter, a typed parameter, a closure over one, a
// generic parameter.
function len(f: AnyFn): number {
  return f.length;
}
function lenTyped(f: Num2): number {
  return f.length;
}
function later_len(f: Num2): () => number {
  return () => f.length;
}
function lenGeneric<F extends Num2>(f: F): number {
  return f.length;
}
function pick(f: AnyFn): AnyFn {
  return f;
}
console.log("param", len(two), len(arrow), len(plain), len(later), len(one), len(K.s));
console.log(
  "typed",
  lenTyped(() => 0),
  lenTyped((a) => a),
  lenTyped((a, b = 1) => a + b),
  later_len(() => 0)(),
  lenGeneric((a) => a),
);

// Stored: a typed variable, an interface field, a record value, a list, a
// returned value, a bound method.
interface Box {
  f: AnyFn;
}
const typedVar: AnyFn = plain;
const box: Box = { f: later };
const box2: Box = { f: two };
const rec: Record<string, AnyFn> = { a: one, b: plain };
const held: AnyFn[] = [two, arrow, plain];
const ret = pick(K.s);
const k = new K();
const bound = k.m.bind(k);
console.log("stored", typedVar.length, box.f.length, box2.f.length, rec.a.length, rec.b.length, ret.length);
console.log("through", len(typedVar), len(box.f), len(rec.b), len(ret), len(bound), held.map((f) => f.length).join(","));

// A callback argument.
const lengths: number[] = [];
[plain, one, later].forEach((f: AnyFn) => lengths.push(f.length));
console.log("callback", lengths.join(","));
