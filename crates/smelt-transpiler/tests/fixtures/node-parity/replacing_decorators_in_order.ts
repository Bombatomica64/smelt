const log: string[] = [];
function say(text: string): string { log.push(text); return text; }
type Made = new (...args: any[]) => object;
function sub<T extends Made>(value: T, context: ClassDecoratorContext) {
  say("sub " + String(context.name) + " " + context.kind);
  return class extends value { static tag = say("tag"); extra = 1; };
}
@sub
class X {
  static origin = say("origin");
  static { say("block " + (this === X)); }
  static make(): X { return new X(); }
  own = 2;
  me(): boolean { return this instanceof X; }
}
say("after " + X.origin + " " + X.make().own + " " + X.make().me());
for (const line of log) console.log(line);

// Several, from the last to the first; some leave the class what it is.
const seen: string[] = [];
function noted(value: Made, context: ClassDecoratorContext): void { seen.push("noted " + context.name + " " + value.name); }
function same<T extends Made>(value: T, context: ClassDecoratorContext): T { seen.push("same " + context.name); return value; }
function wide<T extends Made>(value: T, _context: ClassDecoratorContext) { return class Wide extends value { wide = true; }; }
function tall<T extends Made>(value: T, _context: ClassDecoratorContext) { return class Tall extends value { tall = this.constructor.name; }; }
@noted @tall @same @wide @noted
class Box { size = 1; }
console.log(seen.join(", "));
console.log(Box.name, new Box());
