function f(a: number, b: string = "db", c?: boolean): string {
  return `${a} ${b} ${c} ${arguments.length}`;
}
function wrap<A extends unknown[], R>(fn: (...a: A) => R): (...a: A) => R {
  return (...a) => fn(...a);
}
const wf = wrap(f);
console.log(wf(1), wf(1, undefined), wf(1, "k", true), wf.length);
const wl = wrap((...x: number[]) => x.length);
console.log(wl(), wl(1, 2));
function partial<A, B extends unknown[], R>(fn: (a: A, ...b: B) => R, a: A): (...b: B) => R {
  return (...b) => fn(a, ...b);
}
const pf = partial(f, 7);
console.log(pf(), pf(undefined), pf("b", false));
const s = new Set([1, 2, 3]);
console.log(((...z: number[]) => z.length)(...s), Math.max(...s));
export {};
