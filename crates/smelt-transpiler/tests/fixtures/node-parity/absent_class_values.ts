// A generic class whose type parameter holds a null.
class Cell<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  get(): T { return this.value; }
  set(next: T): void { this.value = next; }
  isNull(): boolean { return this.value === null; }
  isUndefined(): boolean { return this.value === undefined; }
  kind(): string { return typeof this.value; }
  text(): string { return `${this.value}`; }
  or(d: T): T { return this.value ?? d; }
  swap(next: T): T { const old = this.value; this.value = next; return old; }
  both(other: Cell<T>): string { return other.text() + "|" + this.text(); }
}
const n = new Cell<number | null>(null);
const u = new Cell<number | undefined>(undefined);
const p = new Cell(1);
console.log(n.get(), u.get(), p.get());
console.log(n.isNull(), u.isNull(), p.isNull(), n.isUndefined(), u.isUndefined());
console.log(n.kind(), u.kind(), p.kind(), n.text(), u.text(), p.text());
console.log(n.or(4), u.or(5), p.or(6));
console.log(n.swap(3), n.get(), u.swap(3), u.get(), n.swap(null), n.text());
console.log(n.both(new Cell<number | null>(null)), JSON.stringify(n), JSON.stringify(u));
const list: Cell<number | null>[] = [n, new Cell<number | null>(7)];
console.log(list.map((c) => c.text()).join(), list[0] === n, list.indexOf(n));
function show<T>(c: Cell<T>): string { return c.text() + "/" + String(c.value) + "/" + (c.get() === null); }
console.log(show(n), show(u), show(p));
function wrap<T>(v: T): Cell<T> { return new Cell(v); }
console.log(wrap<number | null>(null).text(), wrap<string | undefined>(undefined).text(), wrap(2).text());
