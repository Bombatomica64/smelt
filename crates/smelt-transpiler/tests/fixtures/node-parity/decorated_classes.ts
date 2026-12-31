type AnyClass = abstract new (...args: any) => object;
const log: string[] = [];
function register(value: AnyClass, context: ClassDecoratorContext): void {
  log.push("register " + context.kind + " " + context.name + " " + value.name);
}
function tagged(tag: string) {
  log.push("make " + tag);
  return (value: AnyClass, context: ClassDecoratorContext): void => {
    log.push("call " + tag);
    context.addInitializer(function (this: any) { log.push("added " + tag + " " + this.origin); });
  };
}
function noted(value: (this: Point) => number, context: ClassMethodDecoratorContext<Point>): (this: Point) => number {
  log.push("member " + String(context.name));
  return function (this: Point): number { return value.call(this) + 0.5; };
}
function step(name: string): string { log.push("static " + name); return name; }

// The decorators are evaluated from the first to the last and called from the last to the first, after those of the
// members and before the static fields. What they add runs after these.
@register
@tagged("a")
@tagged("b")
export class Point {
  static origin = step("origin");
  constructor(readonly x: number) {}
  @noted twice(): number { return this.x * 2; }
  static { step("block"); }
  static at(x: number): Point { return new Point(x); }
}
console.log(log.splice(0).join("\n"));
console.log(new Point(3).twice(), Point.at(4).x, Point.origin);

// Nothing but the decorator, which is given the class.
const known = new Map<string, AnyClass>();
function sealed(value: AnyClass, { name }: ClassDecoratorContext): void { known.set(name ?? "", value); }
@sealed class Bare {}
console.log(known.get("Bare")!.name, new Bare() instanceof Bare, known.size);

// With a type parameter, a base and a decorated base.
@sealed class Box<T> { held: T[] = []; put(one: T): number { return this.held.push(one); } }
@sealed class Pixel extends Point { constructor(x: number, readonly depth: number) { super(x); } }
const box = new Box<string>();
console.log(box.put("a"), box.held[0].length, new Pixel(5, 2).twice(), [...known.keys()].join());

// A decorator with a type of its own for the class it takes.
function counted<C extends typeof Tally>(value: C, context: ClassDecoratorContext<C>): void {
  context.addInitializer(() => { value.count += 10; });
}
@counted class Tally { static count = 1; static next(): number { return ++this.count; } }
console.log(Tally.next());

// Made on each call, and an expression with a name.
function make(tag: string) {
  @tagged(tag) class Made { static origin = "in " + tag; read(): string { return tag; } }
  return new Made().read();
}
console.log(make("c"), make("d"), log.splice(0).join());
const Named = @tagged("e") class Inner { static origin = "inner"; };
console.log(Named.name, Named.origin, log.splice(0).join());
