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
// The base ignores its `T` and the override asks, through a call typed at the base.
class Quiet { calls = 0; seen<T>(value: T): string { this.calls += 1; return "quiet"; } }
class Loud extends Quiet { seen<U>(value: U): string { this.calls += 1; return typeof value; } }
class Louder extends Loud { all: string[] = []; seen<V>(value: V): string { const text = JSON.stringify([value]); this.all.push(text); return text + super.seen(value); } }
function through(quiet: Quiet, a: number | null, b: number | undefined): string { return quiet.seen(a) + quiet.seen(b) + quiet.calls; }
function passed<T>(quiet: Quiet, value: T): string { return quiet.seen(value); }
console.log(through(new Quiet(), null, undefined), through(new Loud(), null, undefined), through(new Louder(), null, undefined));
console.log(passed(new Loud(), null as number | null), passed(new Louder(), undefined as number | undefined));
