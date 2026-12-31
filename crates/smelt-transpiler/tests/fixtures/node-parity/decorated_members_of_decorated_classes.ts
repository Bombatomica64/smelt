type AnyClass = abstract new (...args: any) => object;
const log: string[] = [];
function sealed(value: AnyClass, context: ClassDecoratorContext): void { log.push("sealed " + context.name); }
function louder(value: (this: any) => string, _context: ClassGetterDecoratorContext): (this: any) => string {
  return function (this: any): string { return "replaced " + value.call(this); };
}
function trimmed(value: (this: any, text: string) => void, _context: ClassSetterDecoratorContext): (this: any, text: string) => void {
  return function (this: any, text: string): void { value.call(this, text.trim()); };
}
function arrow(value: (this: any, by: number) => number, _context: ClassMethodDecoratorContext): (by: number) => number {
  return (by) => by * 100;
}
function doubled(value: ClassAccessorDecoratorTarget<any, number>, _context: ClassAccessorDecoratorContext): ClassAccessorDecoratorResult<any, number> {
  return { get(this: any): number { return value.get.call(this) * 2; }, init: (first) => first + 1 };
}
function twice(value: (this: any, name: string) => string, _context: ClassMethodDecoratorContext): (this: any, name: string) => string {
  return function (this: any, name: string): string { return value.call(this, name) + value.call(this, name); };
}
function captured(value: (this: any) => string, context: ClassMethodDecoratorContext): void {
  context.addInitializer(function (this: any) { log.push("captured " + value.call(this)); });
}
function shown(_value: undefined, context: ClassFieldDecoratorContext): (first: string) => string {
  return (first) => String(context.name) + "=" + first;
}
@sealed
class Example {
  @shown name: string = "one";
  @doubled accessor size = 3;
  @louder get title(): string { return "title of " + this.name; }
  @trimmed set label(text: string) { this.name = text; }
  @arrow grow(by: number): number { return by + this.size; }
  @twice static make(name: string): string { return "made " + name; }
  word = "w";
  @captured own(): string { return "own " + (this instanceof Example); }
  static plain(name: string): string { return "plain " + name; }
}
const example = new Example();
console.log(log.join());
console.log(example.name, example.size, example.title, example.grow(2), example.own());
example.label = "  two ";
example.size = 7;
console.log(example.name, example.size, Example.make("a"), Example.plain("b"));
