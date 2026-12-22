// What the checker gives each type parameter at a call, whatever today's
// lowering enters it at: explicit, inferred, a default, an overload's, `any`,
// a constructor's and a generic function's used as a value.

function same<T>(value: T): T {
  return value;
}

function either<T>(first: T, others: T[]): T {
  return others.length > 0 ? others[0] : first;
}

function tagged<T, Tag = string>(value: T, tag?: Tag): T {
  return tag === undefined ? value : value;
}

function sized<T>(items: T[]): number;
function sized(text: string): number;
function sized<T>(value: T[] | string): number {
  return value.length;
}

function twice<T>(value: T, step: (value: T) => T): T {
  return step(step(value));
}

class Box<T> {
  held: T;

  constructor(held: T) {
    this.held = held;
  }

  paired<U>(other: U): [T, U] {
    return [this.held, other];
  }
}

function loose(value: any): string {
  return String(same(value));
}

function measure<T>(value: T | string): number {
  return typeof value === "string" ? value.length : 0;
}

// `T` is what is left without the string: a union no value here has.
function record(held: string | boolean | { count: number }): number {
  return measure(held);
}

abstract class Shape {}

class Square extends Shape {
  side = 2;
}

class Circle extends Shape {
  radius = 1;
}

// The same, with a member the lowering replaces by its subclasses.
function shape(held: string | boolean | Shape): number {
  return measure(held);
}

function both<A, B>(first: A, second: B): string {
  return String(first) + String(second);
}

// One slot gives `both` an `unknown` and an `any`: only the first is a type.
function join(step: (first: unknown, second: any) => string): string {
  return step("left", 1);
}

const mixed: (number | string)[] = ["b", 2];
console.log(same("a"), same<number>(1));
console.log(either<number | string>(1, mixed), either<number | string>(1, []));
console.log(tagged<number, boolean>(4));
console.log(tagged(3), sized([1, 2, 3]), sized("four"));
console.log(twice(2, same), twice("c", same<string>), loose(5));
console.log(new Box(2.5).held, new Box("k").paired(true).join(","));
console.log(record("four"), record({ count: 2 }), shape("one"), shape(new Square()), shape(new Circle()));
console.log(join(both));
