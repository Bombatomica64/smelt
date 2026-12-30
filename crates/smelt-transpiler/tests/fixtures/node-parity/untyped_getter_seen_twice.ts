export {};
// The record is also the type a class instance and another record are seen at.
interface HasN { n: number; kept?: number }
class Counter {
  kept = 1;
  get n(): number { return this.kept; }
  set n(to: number) { this.kept = to; }
}
interface Wide { n: number; kept?: number; name: string }
const bump = (one: HasN): number => { one.n += 1; return one.n; };
const counter = new Counter();
const wide: Wide = { n: 5, name: "w" };
console.log(bump(counter), bump(wide), wide.n);
const raw: any = { kept: 1, get n() { return this.kept * 10; }, set n(to: number) { this.kept = to; } };
const seen: HasN = raw;
console.log(seen.n, bump(seen), raw.kept, seen.kept);
raw.kept = 7;
console.log(seen.n, JSON.stringify(seen));
seen.kept = 8;
console.log(raw.n, seen.n);
const plain: any = { n: 3 };
const other: HasN = plain;
plain.n = 4;
console.log(other.n, bump(other), plain.n);
