// `Function.length` of a method read as a value, of a callable parameter a
// closure captures, and the identity of a function stored through an
// erased-rest record slot.
type AnyFn = (...args: never) => unknown;

class K {
  m(a: number, b: number, c: number, d: number): number {
    return a + b + c + d;
  }
  withDefault(a: number, b = 2, ...rest: number[]): number {
    return a + b + rest.length;
  }
  static s(a: number, b: number): number {
    return a + b;
  }
}
const k = new K();
function len(f: AnyFn): number {
  return f.length;
}
const held: AnyFn[] = [k.m, k.withDefault, K.prototype.m];
console.log("method", len(k.m), k.m.length, len(k.withDefault), len(K.s), held.map((f) => f.length).join(","), k.m === new K().m);

const arrow = <T,>(a: T, b: T, c: T): T[] => [a, b, c];
const zero = (): number => 0;
const wrapped = (f: AnyFn) => (...xs: number[]): number => f.length + xs.length;
function counter(f: AnyFn): () => number {
  return () => f.length;
}
console.log("captured", wrapped(arrow)(1, 2), wrapped(zero)(), wrapped(arrow).length, counter(arrow)(), counter(zero)(), counter(k.m)());

interface Box {
  f: AnyFn;
}
function plain(a: number, b: number): number {
  return a + b;
}
const box: Box = { f: plain };
const other: Box = { f: zero };
console.log("record", box.f === plain, other.f === plain, box.f.length);
