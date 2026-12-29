function both(f: (a: number, b: number) => number): (a: number, b: number) => number {
  return function (...args: number[]) { return f(args[0] ?? 0, args[1] ?? 0) + args.length; };
}
console.log(both((a, b) => a - b)(10, 4));
const kept: (a: number, b: string) => number = (...rest) => rest.length;
console.log(kept(1, "x"));
const loose: (a: number, b: number) => string = (...rest: any[]) => rest.join("+");
console.log(loose(3, 4));
const typed: (...xs: number[]) => number = (...rest: any[]) => rest.length;
console.log(typed(3, 4, 5));
function holder(): { run: (a: string, b: string) => string } {
  return { run: (...parts: string[]) => parts.join("/") };
}
console.log(holder().run("p", "q"));
function applied<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return function (this: unknown, ...args: A): R { return f.apply(this, args); };
}
console.log(applied((a: number, b: string) => b.repeat(a))(2, "ab"));
function named(f: (a: number, b?: string) => string): (a: number, b?: string) => string {
  return function (...args: [number, string?]) { return f(...args) + args.length; };
}
console.log(named((a, b) => `${a}${b ?? "-"}`)(1, "z"));
