// Abstract properties and accessors, answered by a field, a getter or a pair.
export {};
abstract class Source {
  abstract next: number;
  abstract readonly label: string;
  abstract note?: string;
  twice(): number { return this.next * 2; }
  bump(): void { this.next += 10; }
  describe(): string { return `${this.label}:${this.next}:${this.note ?? "-"}`; }
}
class Counter extends Source {
  private taken = 0;
  writes: number[] = [];
  get next(): number { this.taken += 1; return this.taken; }
  set next(value) { this.writes.push(value); this.taken = value; }
  get label(): string { return "counter"; }
  note = "n";
}
class Fixed extends Source {
  next = 9;
  constructor(readonly label: string) { super(); }
  note?: string;
  own(): number { this.next++; return this.next; }
}
class Child extends Fixed { constructor() { super("child"); } get size(): number { return this.next; } }
abstract class Middle extends Source { abstract next: number; name = "m"; }
class Leaf extends Middle { label = "leaf"; get next(): number { return 3; } set next(_: number) {} get note(): string { return this.name; } set note(v: string) { this.name = v; } }
abstract class Box<T> { abstract value: T; abstract get text(): string; show(): string { return `${this.text}=${this.value}`; } }
class Sized extends Box<number> { get value(): number { return 4; } set value(_: number) {} text = "sized"; }
class Named extends Box<string> { value = "v"; get text(): string { return "named"; } }

const run = (s: Source): void => { console.log(s.next, s.twice()); s.next = 20; s.bump(); console.log(s.next, s.describe()); };
const counter = new Counter(); run(counter); console.log(counter.writes.join());
const fixed = new Fixed("fixed"); run(fixed); console.log(fixed.own(), fixed.next, fixed.label);
const child = new Child(); run(child); console.log(child.size);
const leaf = new Leaf(); run(leaf); leaf.note = "w"; console.log(leaf.describe(), leaf.name);
for (const box of [new Sized(), new Named()]) console.log(box.show());
const sized: Box<number> = new Sized(); console.log(sized.value, sized.text);
console.log(JSON.stringify(fixed));
