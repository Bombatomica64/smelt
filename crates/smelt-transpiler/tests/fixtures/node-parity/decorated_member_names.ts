// Members named what no function can be, and the name the decorator reads off each.
const log: string[] = [];
const seen: unknown[] = [];
function traced(value: any, context: DecoratorContext): any {
  log.push(`${context.kind} ${String(context.name)}: ${value.name}`);
  seen.push(value);
  return function (this: any, ...given: any[]): any { return value.apply(this, given); };
}
function noted(value: unknown, _context: DecoratorContext): any { seen.push(value); return undefined; }
function started(_value: undefined, context: ClassFieldDecoratorContext): (first: number) => number {
  log.push(`field ${String(context.name)}`);
  return (first) => first + 1;
}
function doubled(value: ClassAccessorDecoratorTarget<any, number>, context: ClassAccessorDecoratorContext) {
  log.push(`accessor ${String(context.name)}`);
  return { get(this: any): number { return value.get.call(this) * 2; } };
}
class Router {
  hits = 0;
  @traced delete(path: string): string { this.hits += 1; return "delete " + path; }
  @traced new(): string { return "new"; }
  @traced eval(text: string): string { return "eval " + text; }
  @traced arguments(): string { return "arguments"; }
  @traced static default(): string { return "default"; }
  @traced get class(): number { return this.hits; }
  @traced set class(hits: number) { this.hits = hits; }
  @traced #run(): string { return "run " + this.hits; }
  @traced "x y"(): string { return "x y"; }
  @started static delete = 1;
  @started in = 2;
  @doubled accessor if = 3;
  @doubled static accessor for = 4;
  run(): string { return this.#run(); }
}
const router = new Router();
console.log(log.join("\n"));
console.log(router.delete("/a"), router.new(), router.eval("1"), router.arguments(), Router.default(), router["x y"]());
router.class = 7;
console.log(router.class, router.run(), Router.delete, router.in, router.if, Router.for);

// A class whose name begins what a function is written with, and a static method of its name.
seen.length = 0;
class func { @noted @noted @traced run(): number { return 1; } @noted @traced static func(): number { return 2; } }
console.log(new func().run(), func.func(), seen[3] === seen[4], seen.length);
