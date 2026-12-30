// A function with a receiver, wrapped by a generic one.
class Tally { n = 0; add: (this: Tally, by: number) => number = function (this: Tally, by: number) { this.n += by; return this.n; }; }
function wrap<T, A extends unknown[], R>(f: (this: T, ...args: A) => R): (this: T, ...args: A) => R { return function (this: T, ...args: A): R { return f.call(this, ...args); }; }
const w = wrap(function (this: Tally, by: number): number { return this.add(by) * 2; });
const t = new Tally();
console.log(w.call(t, 3), w.apply(t, [4]), t.n);
export {};
