// A private name belongs to the class body that declares it.
class Point {
  #x: number;
  static #made = 0;
  constructor(x: number) { this.#x = x; Point.#made += 1; }
  static isPoint(value: object): value is Point { return #x in value; }
  static isClass(value: any): boolean { return #made in value; }
  equals(other: unknown): boolean {
    return typeof other === "object" && other !== null && #x in other && other.#x === this.#x;
  }
  sum(other: Point | { x: number }): number {
    if (#x in other) return this.#x + other.#x;
    return this.#x + other.x * 100;
  }
  shadowed(Point: any): boolean { return #x in Point; }
}
class Point3 extends Point { z = 1; }
console.log(Point.isPoint(new Point(1)), Point.isPoint({ x: 1 }), Point.isPoint(new Point3(2)), Point.isPoint({ "#x": 1 }));
console.log(new Point(1).equals(new Point(1)), new Point(1).equals(new Point(2)), new Point(1).equals("a"), new Point(1).equals({}));
console.log(Point.isClass(Point), Point.isClass(new Point(1)), Point.isClass(Point3));
console.log(new Point(1).sum(new Point(2)), new Point(1).sum({ x: 3 }), new Point(1).shadowed(new Point(1)), new Point(1).shadowed({}));

// A method, an accessor, and the same name in a subclass.
class Named {
  #secret(): number { return 1; }
  get #size(): number { return 2; }
  static has(value: object): string { return `${#secret in value} ${#size in value}`; }
  total(): number { return this.#secret() + this.#size; }
}
class Renamed extends Named {
  #secret = "own";
  static own(value: object): boolean { return #secret in value; }
  read(): string { return this.#secret; }
}
console.log(Named.has(new Named()), Named.has(new Renamed()), Named.has([]), Renamed.own(new Named()), Renamed.own(new Renamed()));
console.log(new Named().total(), new Renamed().read());

// A generic class, a class in a class, and one class per evaluation.
class Box<T> {
  #value: T;
  constructor(value: T) { this.#value = value; }
  static unwrap(value: any): unknown { return #value in value ? value.#value : value; }
}
console.log(Box.unwrap(new Box(7)), Box.unwrap([1]));
class Outer {
  #o = 1;
  check(value: object): boolean {
    class Inner { #i = 2; both(v: object): string { return `${#o in v} ${#i in v}`; } }
    console.log(new Inner().both(this), new Inner().both(new Inner()));
    return [value].some((v) => #o in v);
  }
}
console.log(new Outer().check(new Outer()), new Outer().check({}));
function make(k: number) {
  return class Made { static k = k; #m = 1; static has(value: any): boolean { return #m in value; } };
}
const A = make(1), B = make(2);
console.log(A.has(new A()), A.has(new B()), B.has(new B()), A.k + B.k);

// `in` needs an object.
const values: any[] = [5, "text", true, null, undefined, Symbol("s"), [1], () => 1, new Map()];
for (const value of values) {
  try { console.log(Point.isClass(value)); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
  try { console.log("length" in value); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
}

// A class with no name, and one evaluated twice.
function plain() { return class Z { tag = 1; #p = 1; has(v: any): boolean { return v instanceof Z; } own(v: any): boolean { return #p in v; } }; }
const P = plain(), Q = plain();
console.log(new P().has(new P()), new P().has(new Q()), new P().own(new P()), new P().own(new Q()));
function anon(k: number) { return class { static k = k; #p = 1; own(v: any): boolean { return #p in v; } }; }
const R = anon(1), S = anon(2);
console.log(new R().own(new R()), new R().own(new S()), R.k, S.k);
