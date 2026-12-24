// `size` and `length` of a type parameter whose constraint is a union of objects.
interface GA { kind: "a"; size: number }
interface GB { kind: "b"; size: number; label: string }
type InPlace = { on: true; length: number } | { on: false; length: number; why: string };
class Box { size: number; constructor(size: number) { this.size = size; } }
class Crate { size: number; length: number; constructor(size: number, length: number) { this.size = size; this.length = length; } }
function size<T extends GA | GB>(s: T): number { return s.size; }
function length<T extends InPlace>(s: T): number { return s.length; }
function boxed<T extends Box | Crate>(s: T): number { return s.size; }
function destructured<T extends GA | GB>(s: T): number { const { size } = s; return size; }
function chained<T extends GA | GB, U extends T>(s: U): number { return s.size; }
function text<T extends { size: string } | { size: string; n: number }>(s: T): string { return s.size; }
function grow<T extends GA | GB>(s: T): T { s.size += 1; return s; }
function all<T extends GA | GB>(list: T[]): number { return list.reduce((sum, s) => sum + s.size, 0); }
class Holder<T extends GA | GB> {
  private held: T;
  constructor(held: T) { this.held = held; }
  size(): number { return this.held.size; }
  kind(): string { return this.held.kind; }
  grow(): number { this.held.size += 1; return this.held.size; }
}
const a: GA = { kind: "a", size: 4 };
const b: GB = { kind: "b", size: 5, label: "l" };
const either: GA | GB = Math.random() < 2 ? b : a;
console.log(size(a), size(b), size(either), length({ on: true, length: 6 }), length({ on: false, length: 7, why: "w" }));
console.log(boxed(new Box(8)), boxed(new Crate(9, 1)), destructured(b), chained(a), text({ size: "XL" }), text({ size: "S", n: 1 }));
console.log(grow(a) === a, a.size, all([a, b]), new Holder(b).size());
const held = new Holder(b);
console.log(held.kind(), held.grow(), b.size);
// Constraints of collections keep counting.
function count<T extends string | number[]>(s: T): number { return s.length; }
function entries<T extends Map<string, number> | Set<string>>(s: T): number { return s.size; }
function items<T extends readonly unknown[]>(s: T): number { return s.length; }
console.log(count("four"), count([1, 2]), entries(new Map([["k", 1]])), entries(new Set(["p", "q"])), items([1, "x", null]));
export {};
