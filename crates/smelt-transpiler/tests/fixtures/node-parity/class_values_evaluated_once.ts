// A property or a call that is a class made per call is evaluated once.
let made = 0;
function make(tag: string, size: number = 1) {
  made++;
  return class Box {
    static named = tag;
    static count = 0;
    constructor(public side: number, public other: number = 7, last?: string) { void last; }
    describe(): string { return `${tag}${size}:${this.side}:${this.other}`; }
  };
}
function both(tag: string) {
  made++;
  class Left { constructor(...items: number[]) { this.n = items.length; } n: number; }
  class Right { constructor(public a: string, public b: string) {} show(): string { return tag + this.a + this.b; } }
  return { Left, Right };
}
function withName() {
  made++;
  return class Named { static label = "static"; static length = 40; };
}
abstract class Unused { abstract go(): void }
console.log(make("a").length, made);
console.log(make("b", make("c", make("d", make("e").length).length).length).length, made);
console.log(new (make("f", make("g", make("h").length).length))(1).describe(), made);
console.log(both("l").Left.length, both("m").Right.length, made);
console.log(new (both("n").Right)("x", "y").show(), new (both("o").Left)(1, 2, 3).n, made);
console.log(both(both(both("p").Right.name).Right.name).Right.name, made);
console.log(withName().length, withName().name, withName().label, made);
const held = both("q");
const pairOf: [string, string] = ["s", "t"];
console.log(new held.Right(...pairOf).show(), new held.Left() instanceof held.Left, new held.Left() instanceof both("r").Left, made);
console.log(typeof make("z").prototype, make("z").named, make("y").count, made);

class Extended extends both("u").Right { kept = 3; }
const extended = new Extended("v", "w");
console.log(extended.show(), extended.kept, made);
function abstracted(t: number) {
  made++;
  abstract class Abstract { constructor(public x: number, public y: number) {} abstract go(): number; static t = t; }
  return Abstract;
}
const erased: any = abstracted(3);
console.log(abstracted(1).length, abstracted(2).name, Object.keys(erased), erased.length, erased.t, made);
