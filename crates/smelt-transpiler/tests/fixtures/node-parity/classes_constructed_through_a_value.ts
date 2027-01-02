// A class whose constructor takes anything, read as an object and called as a value.
type AnyClass = abstract new (...args: any) => object;
function sealed(value: AnyClass): void { console.log(typeof value, value.name); }
class Example {
  static word = "w";
  static make(name: string): string { return "made " + name + (this as any).word; }
}
sealed(Example);
console.log(Example.make("a"), new Example() instanceof Example);

// A parameter that is constructed, directly, with a list, and in a closure.
class Counted {
  count: number;
  constructor(...args: any[]) { this.count = args.length; }
}
type Maker = new (...args: any[]) => any;
function direct(made: Maker): any { return new made(1, 2, 3); }
function spread(made: Maker, args: any[]): any { return new made(...args); }
function later(made: Maker): () => any { return () => new made("x"); }
function passed(made: Maker): any { return direct(made); }
console.log(direct(Counted).count, spread(Counted, [1, 2]).count, later(Counted)().count, passed(Counted).count);
console.log(direct(Counted) instanceof Counted);
export {};
