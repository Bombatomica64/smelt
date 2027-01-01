type Constructor<T = object> = new (...args: any[]) => T;
const unit = 2;
function Scaled<T extends Constructor<{ size: number }>>(Base: T) {
  return class extends Base { scaled() { return this.size * unit; } static from() { return new this(); } };
}
function Named<T extends Constructor>(Base: T, name: string) { return class extends Base { label = name; }; }
function make(n: number) {
  class Box { static made = 0; size = n; constructor() { Box.made++; } }
  const Big = Named(Scaled(Box), "big" + n);
  const one = new Big(), two = new Big();
  return [one.scaled(), two.label, Box.made, Big.made, one instanceof Box, Big.from() instanceof Big].join();
}
console.log(make(3), make(4));
function hidden(unit: string) { class Box { size = 1; } const B = Named(Box, unit); return new B().label + new B().size; }
console.log(hidden("u"));
for (const k of [1, 2]) { const run = () => { const Local = class { size = k; }; return new (Scaled(Local))().scaled(); }; console.log(run()); }
function Coded<T extends Constructor<Error>>(Base: T, code: number) {
  return class Coded extends Base { code = code; };
}
class Problem extends Error { kind = "p"; }
const E1 = Coded(Problem, 7), E2 = Coded(Error, 8);
try { throw new E1("bad"); } catch (e) { if (e instanceof E1) console.log(e.message, e.code, e.kind, e instanceof Error); }
const e2 = new E2("other");
console.log(e2.message, e2.code, e2 instanceof Error);
function local(n: number) { class In { n = n; } const M = Coded2(In); return new M().n + new M().k; }
function Coded2<T extends Constructor>(Base: T) { return class extends Base { k = 1; }; }
console.log(local(5));
