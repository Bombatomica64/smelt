type Made<T> = new (...args: any[]) => T;
let made = 0;
function counted<T extends Made<object>>(Base: T, _context: ClassDecoratorContext) {
  return class extends Base {
    static label = "counted";
    stamp = ++made;
    describe(): string { return "stamp " + this.stamp; }
  };
}
@counted
export class Shape {
  static origin = "zero";
  constructor(public side: number) {}
  area(): number { return this.side * this.side; }
  static unit(): Shape { return new Shape(1); }
}
@counted
class Circle extends Shape {
  area(): number { return Math.round(3 * this.side); }
}
function show(shape: Shape): string { return shape.area() + " " + (shape instanceof Shape); }
console.log(show(new Shape(3)), show(new Circle(4)), show(Shape.unit()));
console.log(made, Shape.origin, Shape.name, Circle.origin);
console.log((new Shape(2) as any).describe(), (Shape as any).label);
console.log(new Circle(1) instanceof Shape, new Shape(1) instanceof Circle);

// The class that stands there is as generic as the one written.
@counted
export class Pair<A, B> {
  constructor(public first: A, public second: B) {}
  swap(): Pair<B, A> { return new Pair(this.second, this.first); }
}
function first<A>(pair: Pair<A, unknown>): A { return pair.first; }
const number: number = first(new Pair(1, "a"));
console.log(number + 1, new Pair(1, "a").swap().first, new Pair(1, 2) instanceof Pair);
