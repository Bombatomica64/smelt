export {};
class Tower<T> {
  up: Tower<T[]> | null = null;
  constructor(public value: T) {}
  raise(): Tower<T[]> { this.up = new Tower<T[]>([this.value]); return this.up; }
}
const tower = new Tower(5);
const raised = tower.raise();
raised.value.push(6);
console.log(tower.value + 1, tower.up?.value.length, raised.raise().value[0]?.length);
// Through what a field starts as, and in a class that extends one instance.
class Wrapped<T> {
  inner = new Array<Wrapped<T[]>>();
  constructor(readonly value: T) {}
}
class Special extends Wrapped<string> { shout(): string { return this.value.toUpperCase(); } }
const special = new Special("s");
special.inner.push(new Wrapped(["t", "u"]));
console.log(special.shout(), special.inner[0]?.value.length);
// A method that answers a larger instance holds none: the class keeps its type.
class Seq<T> {
  constructor(readonly items: T[]) {}
  chunk(): Seq<T[]> { return new Seq<T[]>([this.items]); }
  first(): T | undefined { return this.items[0]; }
}
const seq = new Seq([1, 2, 3]);
console.log(seq.chunk().first()?.length, seq.chunk().chunk().items[0]?.[0]?.[1]);
