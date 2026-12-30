// A decorator that returns a function it declares.
const seen: string[] = [];
function note<This, A extends unknown[], R>(value: (this: This, ...args: A) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: A) => R>): void {
  seen.push(`${context.kind} ${String(context.name)} ${context.static} ${context.private}`);
}
function traced<This, A extends unknown[], R>(value: (this: This, ...args: A) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: A) => R>) {
  const name = String(context.name);
  function replacement(this: This, ...args: A): R { seen.push(`enter ${name}`); const r = value.call(this, ...args); seen.push("exit"); return r; }
  return replacement;
}
class C {
  base = 2;
  @traced run(x: number): number { return x + this.base; }
  @note @traced join(a: string, b: string): string { return a + b + this.base; }
  @note plain(): void { seen.push("plain"); }
}
class D extends C { base = 10; sub(x: number) { return this.run(x) * 2; } }
const c = new C(); const p = new D();
c.plain();
console.log(c.run(1), p.run(1), c.join("x", "a"), p.sub(9), seen.join());
export {};
