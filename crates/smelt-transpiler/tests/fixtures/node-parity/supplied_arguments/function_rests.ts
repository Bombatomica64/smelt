type Pick2 = (a: number, b: string) => string;
const joined: Pick2 = function (...given) { return given[0].toFixed(1) + given[1]; };
console.log(joined(1, "x"));
const tail: (n: number, a: string, b: boolean) => string = function (n, ...rest) { return n + rest[0] + rest[1] + rest.length; };
console.log(tail(1, "q", true));
const none: () => number = function (...given) { return given.length; };
console.log(none());
function wrap(f: (...args: [number, string?]) => string): (...args: [number, string?]) => string {
  return function (...args: [number, string?]) { return f(...args) + args.length; };
}
const w = wrap((n, s) => `${n}${s}`);
console.log(w(1), w(1, "z"), w(1, undefined));
class K { base = 10; run(g: (...xs: [number, number]) => number) { return g(1, 2) + this.base; } }
console.log(new K().run(function (...xs) { return xs[0] - xs[1]; }));
const nested = function (...xs: [number, string]) { return () => xs[1] + xs[0]; };
console.log(nested(3, "k")());
function applied<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return function (this: unknown, ...args: A): R {
    return f.apply(this, args);
  };
}
console.log(applied((a: number, b: number) => a - b)(10, 4), applied((a: number, b: string) => a + b.length)(10, "abc"));
export {};
