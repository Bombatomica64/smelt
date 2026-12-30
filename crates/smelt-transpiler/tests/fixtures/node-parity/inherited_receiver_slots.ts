// A function stored in a base class runs on the instance a subclass's body calls it
// on; a method of the same class is called as a method, also where it has a slot.
const step = function (this: Stored, by: number): number { this.n += by; return this.n; };
class Stored {
  n = 1;
  grow: (this: Stored, by: number) => number = step;
  slot?: (this: Stored, by: number) => number;
}
class Sub extends Stored {
  twice(): number { return this.grow(1) + this.grow(10); }
  maybe(): number { return this.slot ? this.slot(100) : -1; }
}
class Leaf extends Sub {
  more(): number { return this.grow(5) + this.twice(); }
}
const sub = new Sub();
const other = new Leaf();
console.log(sub.twice(), sub.n, sub.maybe());
sub.slot = step;
console.log(sub.maybe(), sub.n, other.more(), other.n);

abstract class Finder<V> {
  abstract find(key: string): V | undefined;
  first(key: string): string { return String(this.find(key)); }
}
abstract class Sure<V> extends Finder<V> {
  abstract find(key: string): V;
  use(): V { return this.find("used"); }
}
class Length extends Sure<number> {
  extra = 3;
  find(key: string): number { return key.length + this.extra; }
}
const length = new Length();
console.log(length.use() + 1, length.first("abc"), length.find("ab"));
export {};
