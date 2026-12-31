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
  static #maybe?: (this: any, by: number) => string;
  static own(): string { return Slots.#own(); }
  static asked(): string { return Slots.#maybe?.(1) + " " + this.#maybe?.(2); }
  static fillMaybe(): void { Slots.#maybe = function (this: any, by: number): string { return seen(this) + by; }; }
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

console.log(Slots.asked());
Slots.fillMaybe();
console.log(Slots.asked());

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

// A class made on each call.
function make(tag: string) {
  return class Made {
    static tag = tag;
    static run: (this: any) => string = function (this: any): string { return (this === Made) + " " + this?.tag; };
    static through(): string { return this.run(); }
  };
}
const A = make("a"), B = make("b");
console.log(A.run(), B.run(), A.through(), B.through());

// Nothing in the slots of this class asks for a receiver: a call makes none.
class Tools {
  static speak: (text: string, times?: number) => string = (text, times) => text + String(times);
  static twice: (by: number) => number = function (by: number): number { return by * 2; };
}
function plain(): string { return Tools.speak("a") + String(Tools.twice(4)); }
console.log(plain());
Tools.speak = (text) => text + "!";
console.log(plain());

// A named function in a slot asks as one written there does.
class Named { static tag = "N"; static ask: () => string = asks; }
function asks(this: any): string { return "asked " + this?.tag; }
console.log(Named.ask());

// The first function gives the class away, and the second slot gets one that asks.
class Open {
  static tag = "O";
  static say: (text: string) => string = (text) => "typed " + text;
  static give: () => void = function (this: any): void { this["say"] = function (this: any, text: string): string { return text + " " + this?.tag; }; };
}
function said(): string { return Open.say("a"); }
console.log(said());
Open.give();
console.log(said());

// A class with a type parameter that no argument says.
class Pair<T> {
  static made: () => unknown = function (this: unknown): unknown { return this; };
  static limit: () => number = () => 2;
  held: T[] = [];
  constructor() { if (Pair.made() !== Pair) throw new Error("another class"); }
  add(one: T): string { if (this.held.length >= Pair.limit()) throw new RangeError("full"); return String(this.held.push(one)); }
}
const pair = new Pair<number>();
console.log(pair.add(1), Pair.made() === Pair);
const Kind = Pair.made() as new () => Pair<string>;
console.log(new Kind().add("a"));

Slots.late().then((text) => console.log(text));
export {};
