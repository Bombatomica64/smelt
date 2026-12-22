// An override and the method it overrides are told the same absent value.
class Base { tag = "b"; show<T>(v: T): string { return this.tag + String(v); } twice<T>(v: T): string { return this.show(v) + this.show(v); }
  arrow<T>(v: T): string { const f = (): string => this.show(v); return f(); } keep<T>(v: T): T { return v; } }
class Sub extends Base { show<U>(v: U): string { return "s" + typeof v + super.show(v); } }
class Leaf extends Sub { keep<V>(v: V): V { return v; } }
function call(b: Base, n: number | null): string { return b.show(n) + b.twice(n) + b.arrow(n) + String(b.keep(n)); }
class St { static say<T>(v: T): string { return "St" + String(v); } static run(n: number | null): string { return this.say(n); } }
class Su extends St { static say<T>(v: T): string { return "Su" + String(v); } }
const n: number | null = null; const u: number | undefined = undefined;
console.log(new Base().show(n), new Sub().show(n), new Leaf().show(n), new Leaf().twice(n), new Leaf().arrow(n), new Leaf().arrow(u));
