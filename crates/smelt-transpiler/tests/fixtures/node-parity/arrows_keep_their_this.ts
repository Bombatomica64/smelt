// An arrow takes `this` from where it is written, not from its call: read as a
// value and stored in another object, called with `call`, `apply` or `bind`, or
// through `any`. A method read the same way takes the receiver of the call,
// unless `bind` fixed it.
class Counter {
  constructor(public label: string, public base: number) {}
  arrow = (n: number): string => `${this.label}:${this.base * n}`;
  later = async (n: number): Promise<string> => `${this.label}:${this.base - n}`;
  method(n: number): string { return `${this.label}:${this.base + n}`; }
  async settled(n: number): Promise<string> { return `${this.label}:${this.base + n}`; }
  literal() {
    return { label: "literal", arrow: (n: number): string => `${this.label}/${n}` };
  }
}
class Loud extends Counter {
  shout(): string { return this.arrow(1).toUpperCase(); }
}
const one = new Counter("one", 10);
const two = new Counter("two", 20);

// The arrow of a class field.
const stored = { label: "stored", base: 1, f: one.arrow, g: one.later };
console.log(stored.f(2), await stored.g(3));
const { arrow, later } = one;
console.log(arrow(1), arrow.call(two, 2), arrow.apply(two, [3]), arrow.bind(two)(4));
console.log(await later(1), await later.call(two, 2), await later.bind(two)(3));
const erased: any = one;
const loose: any = { label: "loose", base: 5, run: erased.arrow };
console.log(loose.run(6), erased.arrow.call(two, 7), [1, 2].map(one.arrow).join());
const loud = new Loud("loud", 3);
const other = { label: "other", base: 4, f: loud.arrow };
console.log(other.f(2), loud.arrow.call(two, 3), loud.shout());

// The arrow of an object literal.
const literal = one.literal();
const moved = { label: "moved", arrow: literal.arrow };
console.log(literal.arrow(1), moved.arrow(2), literal.arrow.call(two, 3), literal.arrow.bind(two)(4));
const held: any = { label: "held", arrow: literal.arrow };
console.log(held.arrow(5));

// The near misses: a method takes the receiver of its call, bound once it keeps it.
const borrowed: any = new Counter("borrowed", 30);
borrowed.taken = one.method;
borrowed.kept = one.method.bind(one);
console.log(borrowed.taken(1), borrowed.kept(2));
const method = one.method;
const bound = one.method.bind(two);
console.log(method.call(two, 1), bound(2), bound.call(one, 3), bound.bind(one)(4));
const slot = { label: "slot", base: 7, f: bound };
console.log(slot.f(5), await one.settled.bind(two)(6), await one.settled.call(two, 7));
