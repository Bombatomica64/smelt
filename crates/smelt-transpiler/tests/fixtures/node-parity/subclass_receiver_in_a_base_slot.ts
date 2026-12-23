export {};
class CodeError extends Error {
  code: number;
  constructor(message: string, code: number) { super(message); this.name = "CodeError"; this.code = code; }
}
function codeOf(e: Error): number { return e instanceof CodeError ? e.code : -1; }
const e: Error = new CodeError("bad", 7);
const errors: Error[] = [new Error("plain"), new CodeError("worse", 8)];
console.log(codeOf(e), errors.map(codeOf).join(), (e as CodeError).code, e.message, e.name);

class A { constructor(readonly n: number) {} listed(): A[] { return [this]; } me(): A { return this; }
  add(into: A[]): void { into.push(this); } show(): string { return describe(this); } }
class B extends A {}
function describe(a: A): string { return a instanceof B ? "B" : "A"; }
const a: A = new B(1);
const into: A[] = [];
new B(2).add(into);
console.log(a, describe(a), into, describe(into[0]), new B(3).show(), describe(new B(4).me()), describe(new B(5).listed()[0]));

// `this` handed on by a method that also calls one the subclass overrides, and
// one that reaches the overridden method with `super`.
class P {
  constructor(readonly n: number) {}
  sound(): string { return "..."; }
  noise(heard: P[]): string { heard.push(this); return this.sound() + this.n; }
}
class Q extends P {
  sound(): string { return "q"; }
  noise(heard: P[]): string { heard.push(this); return super.sound() + this.sound() + super.noise(heard); }
}
class R extends Q { sound(): string { return "r"; } }
const heard: P[] = [];
console.log(new P(1).noise(heard), new Q(2).noise(heard), new R(3).noise(heard));
console.log(heard.map((p) => p.sound()).join());
