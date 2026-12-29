function applyAll<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return function (this: unknown, ...args: A): R { return f.apply(this, args); };
}
function call2(f: (a: number, b?: string) => string, args: [number]): string { return f.apply(null, args); }
function call3(f: (a: number) => number, args: [number, string]): number { return (f as (a: number, b: string) => number).apply(null, args); }
let made = 0;
function make(): [number, string] { made += 1; return [made, "m"]; }
console.log(applyAll((a: number, b: number) => a - b)(10, 4), applyAll((a: { n: number }) => { a.n += 1; return a; })({ n: 1 }));
console.log(call2((a, b) => `${a}/${b}`, [1]), call3((a) => a + 1, [2, "x"]));
console.log(((a: number, b: string) => a + b).apply(null, make()), made);
const seen = applyAll(function (a: number, b: string) { return arguments.length + b + a; });
console.log(seen(1, "z"));
