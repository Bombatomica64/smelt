// A function over a generic argument list, seen as an erased one.
function erasedView<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => unknown {
  const any: any = f;
  return (...args: A) => any(...args);
}
console.log(erasedView((a: number, b: string) => a + b.length)(5, "xyz"));
function tagged<A extends unknown[]>(f: (tag: string, ...args: A) => string): (...args: A) => unknown {
  const any: any = f;
  return (...args: A) => any("t", ...args);
}
console.log(tagged((t, a: number, b: string) => t + a + b)(1, "q"));
function none<A extends unknown[]>(f: (...args: A) => string): unknown { const any: any = f; return any(); }
console.log(none(() => "none"));
function outer<A extends any[]>(f: (...args: A) => number): number { const any: any = f; return any(1, 2) + any(3, 4); }
console.log(outer((a: number, b: number) => a * b));
function dropper<F extends (...args: any[]) => any>(func: F): (...args: Parameters<F>) => ReturnType<F> {
  return (...args: Parameters<F>) => func(...args);
}
function relay<B extends unknown[], R>(g: (...args: B) => R): (...args: B) => unknown {
  return dropper(g);
}
const add = (a: number, b: number): number => a + b;
const viaRelay = relay(add);
console.log(viaRelay(5, 6));
export {};
