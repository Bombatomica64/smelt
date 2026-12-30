// Decorator factories and replacements: the order they are called in, and their calls.
const log: string[] = [];
function times(n: number) {
  log.push(`times ${n}`);
  return function <This>(value: (this: This, x: number) => number, context: ClassMethodDecoratorContext<This, (this: This, x: number) => number>) {
    log.push(`apply ${n} ${String(context.name)}`);
    let calls = 0;
    return function (this: This, x: number): number { calls += 1; return value.call(this, x) * n + calls; };
  };
}
function traced<This, A extends unknown[], R>(value: (this: This, ...args: A) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: A) => R>): (this: This, ...args: A) => R {
  const name = String(context.name);
  return function (this: This, ...args: A): R { log.push(`enter ${name} ${args.join("/")}`); const r = value.call(this, ...args); log.push("exit"); return r; };
}
class C {
  static { log.push("block"); }
  static made = log.push("static");
  base = 2;
  @times(3) @times(5) run(x: number): number { return x + this.base; }
  @traced label(a: string, b: string): string { return `${a}${b}${this.base}`; }
  @traced static of(n: number): C { const c = new C(); c.base = n; return c; }
}
const c = new C();
console.log(c.run(1), c.run(1), c.label("a", "b"), C.of(9).run(1));
console.log(log.join("\n"));
export {};
