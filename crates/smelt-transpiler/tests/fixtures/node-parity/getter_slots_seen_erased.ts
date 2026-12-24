// A property an interface takes from a class getter or an object literal's
// getter, read once the value is held as `unknown`: the getter answers then too.
// `Sized` and `Result` are names the generated Rust spells differently.
export {};
interface Sized { size: number }
interface Measured { size: number; label?: string }
class Counter {
  private items: number[] = [];
  get size(): number { return this.items.length; }
  add(n: number): void { this.items.push(n); }
}
function sizeOf(value: unknown): unknown { return (value as { size: number }).size; }
const first = new Counter();
const sized: Sized = first;
first.add(1);
console.log("class getter", sizeOf(sized), sized.size, sized === first);
const second = new Counter();
const measured: Measured = second;
second.add(1); second.add(2);
console.log("other name", sizeOf(measured), measured.size, measured === second);
let turns = 0;
const literal: Sized = { get size() { return turns; } };
turns = 4;
console.log("literal getter", sizeOf(literal), literal.size);

// The keys of a record whose name is spelled differently: an absent one is none.
interface Result { a?: number; b: string }
function keysOf(value: unknown): string { return Object.keys(value as object).join(); }
const without: Result = { b: "x" };
const same = without;
same.b = "y";
const present: Result = { a: undefined, b: "z" };
console.log("keys", keysOf(without), keysOf(present), JSON.stringify(without), same === without);
