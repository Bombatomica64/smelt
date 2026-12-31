// Decorated fields of classes in functions, of subclasses, of odd names, with stores.
function plus(by: number) { return (_value: undefined, _context: ClassFieldDecoratorContext) => (value: number): number => value + by; }
const asked: ((of: any) => boolean)[] = [];
function tracked(value: ClassAccessorDecoratorTarget<any, number>, context: ClassAccessorDecoratorContext): ClassAccessorDecoratorResult<any, number> {
  asked.push(context.access.has);
  return { set(v: number) { value.set.call(this, v + 1); } };
}
function make(start: number) {
  class Local { @plus(start) at = 1; @tracked accessor step = start; twice(): number { return this.at * 2 + this.step; } }
  return new Local();
}
const one = make(10); const two = make(20); one.step = 5;
console.log(one.twice(), two.twice(), one.at, two.at);
class Base { @plus(1) size = 1; @plus(1) "odd name" = 2; @plus(1) ["computed"] = 3; accessor kept = 5; protected accessor low = 1; lows(): number { return ++this.low; } }
class Derived extends Base { @plus(100) override size = 5; @tracked override accessor kept = 50; more(): number { return super.kept + this.kept; } }
const base = new Base(); const derived = new Derived();
derived.kept = 1; base.kept++;
console.log(base.size, derived.size, base["odd name"], base["computed"], base.kept, derived.kept, derived.more(), derived.lows());
console.log(asked.map((has) => `${has(one)}${has(derived)}${has({})}`).join());
export {};
