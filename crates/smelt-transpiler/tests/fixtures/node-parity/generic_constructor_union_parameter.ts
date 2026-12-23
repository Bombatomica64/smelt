// A constructor parameter that is a union over the class's `T` instantiates the
// class, whichever arm the argument has.
type Opt<T> = { some: true; value: T } | { some: false };
function some<T>(value: T): Opt<T> { return { some: true, value }; }
function none<T>(): Opt<T> { return { some: false }; }
class Holder<T> { first: Opt<T>; rest: Opt<T>[]; constructor(first: Opt<T>, rest: Opt<T>[]) { this.first = first; this.rest = rest; }
  count(): number { return this.rest.filter((o) => o.some).length + (this.first.some ? 1 : 0); } }
const h = new Holder(some(1), [some(2), none<number>()]);
console.log(h.count(), h.first, h.rest.length);
class Chain<T> { value: T; next: Chain<T> | null = null; constructor(value: T) { this.value = value; }
  push(value: T): Chain<T> { const link = new Chain<T>(value); link.next = this; return link; } }
const c = new Chain<number | null>(null);
const d = c.push(3);
console.log(c.value, d.value, d.next === c, d.next?.value === null);
