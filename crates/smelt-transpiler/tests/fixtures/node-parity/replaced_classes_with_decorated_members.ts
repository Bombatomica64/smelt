type Made = new (...args: any[]) => object;
const log: string[] = [];
function logged(method: (this: any, step: number) => number, context: ClassMethodDecoratorContext) {
  log.push("method " + String(context.name));
  return function (this: any, step: number): number { log.push("call"); return method.call(this, step) + 1; };
}
function up(_value: undefined, _context: ClassFieldDecoratorContext) { return (first: number): number => first + 10; }
function kept<T extends Made>(value: T, context: ClassDecoratorContext) {
  context.addInitializer(function (this: any) { log.push("added " + this.name + " " + this.total); });
  log.push("class");
  return class Kept extends value { extra = "e"; };
}
@kept
class Counter {
  static total = 5;
  @up count = 1;
  @logged run(step: number): number { this.count += step; return this.count; }
}
const counter = new Counter();
console.log(counter.run(2), counter.count, (counter as any).extra);
console.log(log.join("; "));

// One that may answer nothing leaves its class then.
let on = false;
function maybe<T extends Made>(value: T, _context: ClassDecoratorContext) {
  if (!on) return undefined;
  return class extends value { on = true; };
}
@maybe class Early { a = 1; }
on = true;
@maybe class Late { b = 2; }
console.log(Early.name, new Early().a, (new Early() as any).on, new Late().b, (new Late() as any).on);
