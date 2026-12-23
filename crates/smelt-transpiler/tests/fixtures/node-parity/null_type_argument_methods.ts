// The same through methods: overrides, `super`, `this` in a copied body, static
// methods, interfaces, function values, async functions and generators.
class Tool { static say<T>(v: T): string { return String(v); } name = "t";
  show<T>(v: T): string { return this.name + String(v); } twice<T>(v: T): string { return this.show(v) + str(v); } }
class Sub extends Tool { show<T>(v: T): string { return "sub" + super.show(v); } }
class Keep<K> { key: K; constructor(key: K) { this.key = key; } tag<T>(v: T): string { return String(v) + typeof this.key; } }
interface Shower { show<T>(v: T): string; }
function via(s: Shower, n: number | null): string { return s.show(n); }
async function later<T>(v: T): Promise<string> { await Promise.resolve(); return String(v); }
function* gen<T>(v: T): Generator<string> { yield String(v); yield typeof v; }
function id<T>(v: T): T { return v; }
function apply<T, U>(v: T, f: (v: T) => U): U { return f(v); }
function str<T>(v: T): string { return String(v); }
function nestedFn<T>(v: T): string { const inner = (w: T): string => String(w); function deep(w: T): string { return typeof w + inner(w); } return deep(v); }
function opt<T>(o: { v: T; w?: T }): string { return String(o.v) + String(o.w); }
function thrower<T>(v: T): string { try { throw v; } catch (e) { return String(e); } }
const n: number | null = null; const u: number | undefined = undefined;
const t = new Tool(); const s = new Sub();
console.log(Tool.say(n), Tool.say(u), t.show(n), t.twice(n), s.show(n), s.twice(n), new Keep(1).tag(n), via(s, n), via(t, n));
console.log([...gen(n)].join(), [...gen(u)].join(), apply(n, str), apply(n, (v) => str(v)), str(id(n)), nestedFn(n), nestedFn(u));
console.log(opt<number | null>({ v: n }), opt<number | null>({ v: 1, w: n }), thrower(n));
console.log([1, n].map(str).join(), [1, n].map((x) => str(x)).join());
later(n).then((x) => console.log(x));
