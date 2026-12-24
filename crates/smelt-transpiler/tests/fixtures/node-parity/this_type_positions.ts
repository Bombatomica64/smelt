// `this` as the type of a parameter, a property, a list element, a callback parameter, a nullable result and a promise.

class Node1 {
  next: this | null = null;
  v: number; constructor(v: number) { this.v = v; }
  link(other: this): this { this.next = other; return this; }
  same(other: this): boolean { return this === other; }
  tail(): this { let at = this; while (at.next) { at = at.next; } return at; }
}
class Tagged extends Node1 { tag = "t" + this.v; }
const a = new Tagged(1), b = new Tagged(2), c = new Tagged(3);
a.link(b.link(c));
console.log(a.next?.tag, a.next?.next?.tag, a.tail().tag, a.tail() === c, a.same(a), a.same(b));

class Shelf<T> {
  items: T[] = [];
  put(item: T): this { this.items.push(item); return this; }
  self(ok: boolean): this | null { return ok ? this : null; }
  async later(): Promise<this> { return this; }
  pair(): this[] { return [this, this]; }
}
class Named<T> extends Shelf<T> {
  name = "none";
  called(name: string): this { this.name = name; return this; }
}
const n = new Named<string>().put("x").called("box").put("y");
console.log(n.name, n.items.length, n instanceof Named);
const m = n.self(true);
console.log(m === n, m?.name, n.self(false));
console.log(n.pair()[1]?.called("again").name, n.name);
const later = await n.later();
console.log(later === n, later.called("late").name, n.name);
export {};
