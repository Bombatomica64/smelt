// A function in a static member runs on the class its call names, however it came there.
class Slots {
  static tag = "T";
  static run: (this: any) => string;
  static other: (this: any) => string = function (this: any): string { return seen(this); };
  static plain: () => string;
  static maybe?: (this: any, by: number) => string;
  static readonly fixed = function (this: any): string { return seen(this); };
  static arrow = (): string => "arrow " + this.tag;
  static fill: (this: any, into: string[]) => void;
  static late: (this: any) => Promise<string>;
  static #own: (this: any) => string = function (this: any): string { return seen(this); };
  static get made(): (this: any) => string { return function (this: any): string { return seen(this); }; }
  static own(): string { return Slots.#own(); }
  static through(): string { return this.run() + " " + this.other(); }
  static first: (this: any) => string = function (this: any): string { return "first " + this.tag; };
  static block: string[] = [];
  static { this.block.push(this.first()); Slots.block.push(Slots.first()); }
}
function seen(of: any): string { return typeof of + " " + (of === Slots) + " " + of?.tag; }
Slots.run = function (this: any): string { return seen(this); };
Slots.plain = function (this: any): string { return seen(this); };
Slots.fill = function (this: any, into: string[]): void { into.push(seen(this)); };
Slots.late = async function (this: any): Promise<string> { await null; return seen(this); };
console.log(Slots.run(), Slots.other(), Slots.plain(), Slots.fixed(), Slots.arrow());
console.log((Slots as any).run(), Slots["run"](), Slots.own(), Slots.made(), Slots.block.join());
console.log(Slots.maybe?.(1), Slots.run?.());
Slots.maybe = function (this: any, by: number): string { return seen(this) + by; };
console.log(Slots.maybe?.(2), Slots.maybe(3), Slots.through());
const into: string[] = [];
Slots.fill(into);
console.log(into.join());

// Replaced after a call, and held apart from the class.
Slots.run = function (this: any): string { return "again " + seen(this); };
console.log(Slots.run());
const { other } = Slots;
const run = Slots.run;
console.log(run(), other(), Slots.run.call(undefined));

// Inherited, and replaced in the subclass alone.
class Sub extends Slots {
  static tag = "S";
  static above(): string { return super.other() + " " + super.through(); }
}
console.log(Sub.run(), Sub.other(), Sub.plain(), Sub.made());
console.log(Sub.through(), Sub.above());
Sub.run = function (this: any): string { return "sub " + seen(this); };
console.log(Sub.run(), Slots.run());

// A receiver with a type of its own.
class Counter {
  static count = 0;
  static step: (this: typeof Counter, by: number) => number = function (this: typeof Counter, by: number): number { this.count += by; return this.count; };
}
console.log(Counter.step(2), Counter.step(3), Counter.count);
Slots.late().then((text) => console.log(text));
export {};
