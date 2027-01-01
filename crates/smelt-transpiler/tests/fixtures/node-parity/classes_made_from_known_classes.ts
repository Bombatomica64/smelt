type Constructor<T = object> = new (...args: any[]) => T;
class Point { constructor(public x: number, public y: number) {} sum() { return this.x + this.y; } static origin = "O"; static make() { return "made " + this.origin; } }
class Name { constructor(public first: string) {} hello() { return "hi " + this.first; } }
function Tagged<T extends Constructor>(Base: T) {
  return class Tagged extends Base { tag = "t"; label() { return this.tag + this.constructor.name; } };
}
const A = Tagged(Point), B = Tagged(Point), N = Tagged(Name);
const a = new A(1, 2), n = new N("ann");
console.log(a.sum(), a.label(), a.x, n.hello(), n.label());
console.log(A === B, a instanceof A, a instanceof B, a instanceof Point);
console.log(A.origin, A.make(), A.name);
function later() { return new B(3, 4).label() + A.origin + (new B(1, 1) instanceof A); }
console.log(later());
class Pair { constructor(public x: number, public y: number) {} sum() { return this.x + this.y; } }
const Counted = <T extends Constructor<{ sum(): number }>>(Base: T) => class extends Base {
  count = 0;
  sum() { this.count++; return super.sum() * 10; }
};
const Twice = Counted(Counted(Pair));
const twice = new Twice(1, 2);
console.log(twice.sum(), twice.count, twice.x, twice instanceof Pair);
