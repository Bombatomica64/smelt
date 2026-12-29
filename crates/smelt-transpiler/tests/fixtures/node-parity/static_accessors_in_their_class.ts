// A class's own bodies read and write its static accessors by the class's name.
class Meter {
  static #total = 1;
  static get #next(): number { return Meter.#total + 1; }
  static set #next(value: number) { Meter.#total = value * 10; }
  static get level(): number { return Meter.#total; }
  static set level(value: number) { Meter.#total = value; }
  static #double = (n: number): number => n * 2;
  static twice(): number[] { return [Meter.#double(4), this.#double(5)]; }
  static read(): number { return Meter.#next; }
  static write(): number { Meter.#next = 2; return Meter.#next; }
  static add(): number { Meter.#next += 2; return Meter.#total; }
  static step(): number { Meter.level++; return Meter.level; }
  static own(): number { this.level = 4; return this.level; }
  static later(): number[] { return [1, 2].map((n) => n * Meter.level); }
  bump(): number { Meter.level += 1; return Meter.level; }
}
class Base {
  static stored = "base";
  static get name2(): string { return Base.stored; }
  static set name2(value: string) { Base.stored = value + "!"; }
}
class Sub extends Base {
  static read(): string { return Sub.name2; }
  static write(): string { Sub.name2 = "sub"; return Sub.name2; }
}
class Tag {
  static text = "tag";
  static get shown(): string { return "<" + this.text + ">"; }
  static set shown(value: string) { this.text = value; }
  static show(): string { return this.shown; }
  static rename(value: string): string { this.shown = value; return this.shown; }
}
class Bold extends Tag {
  static text = "b";
  static get shown(): string { return "*" + this.text + "*"; }
  static set shown(value: string) { this.text = value + value; }
}
class Shadow extends Base {
  static get name2(): string { return "shadow"; }
  static read(): string { return Shadow.name2; }
}
console.log(Meter.read(), Meter.write(), Meter.add(), Meter.step(), Meter.own());
console.log(Meter.later().join(), new Meter().bump());
console.log(Meter.twice().join());
console.log(Sub.read(), Sub.write(), Shadow.read(), Base.name2);
console.log(Tag.show(), Bold.show(), Tag.rename("i"), Bold.rename("x"), Tag.text, Bold.text);
