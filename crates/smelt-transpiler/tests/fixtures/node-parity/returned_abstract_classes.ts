// An abstract class made per call, where an abstract constructor type stands.
function shapes(side: number) {
  abstract class Shape {
    abstract area(): number;
    twice(): number { return 2 * this.area(); }
  }
  class Square extends Shape {
    area(): number { return side * side; }
  }
  const named: abstract new () => Shape = Shape;
  console.log(typeof named);
  return { Shape, make: (): Shape => new Square() };
}
const a = shapes(2);
const b = shapes(3);
const s = a.make();
console.log(s.twice(), b.make().twice());
const held: abstract new () => object = a.Shape;
console.log(typeof held);
console.log(s instanceof a.Shape, s instanceof b.Shape);
// A static that constructs `this` runs on the subclasses of an abstract class.
function kit(n: number) {
  class Base {
    static count = n;
    static create() { this.count++; return new this(); }
    who(): string { return "base"; }
  }
  abstract class Mid extends Base {
    who(): string { return "mid"; }
    abstract more(): string;
  }
  class Leaf extends Mid {
    who(): string { return "leaf"; }
    more(): string { return "more"; }
  }
  return { Base, Mid, Leaf };
}
const k = kit(1);
console.log(k.Base.create().who(), k.Leaf.create().who());
