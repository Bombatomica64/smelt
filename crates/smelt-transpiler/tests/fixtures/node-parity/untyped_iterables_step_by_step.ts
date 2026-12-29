// Walking an untyped iterable takes one item at a time, and leaving the loop closes it.
function* numbers(): Generator<number> {
  let i = 0;
  try { while (true) { console.log("make", i); yield i++; } } finally { console.log("closed"); }
}
function firstThree(values: unknown): void {
  for (const value of values as Iterable<unknown>) { console.log("got", value); if (value === 2) break; }
}
function anyWalk(values: any): void { for (const value of values) { console.log("any", value); if (value === 1) break; } }
function find(values: any, wanted: number): number { for (const value of values) { if (value === wanted) return value * 10; } return -1; }
firstThree(numbers());
anyWalk(numbers());
console.log(find(numbers(), 1));
class Countdown {
  constructor(from: number) { this.from = from; }
  from: number;
  *[Symbol.iterator](): Generator<number> { for (let n = this.from; n > 0; n--) { console.log("step", n); yield n; } }
}
anyWalk(new Countdown(3)); console.log(find(new Countdown(2), 5));
const hand: any = {
  [Symbol.iterator]() {
    let n = 0;
    return { next() { n += 1; return { value: n, done: n > 4 }; }, return() { console.log("returned"); return { value: undefined, done: true }; } };
  },
};
anyWalk(hand); anyWalk(hand); console.log(find(hand, 9));
for (const value of [[1, 2], new Set([1, 5]), new Map([[1, 2]]), "ab", new Uint8Array([7, 1, 8])] as any[]) anyWalk(value);
for (const value of [5, {}, null] as any[]) { try { anyWalk(value); } catch (e) { console.log(e instanceof TypeError); } }
const list: any = [1, 2]; let seen = 0;
for (const value of list) { seen += value; if (list.length < 4) list.push(value + 10); }
console.log(seen, list.length);
function broken(values: any): string { try { for (const value of values) { if (value === 1) throw new Error("stop " + value); } } catch (e) { return (e as Error).message; } return "none"; }
console.log(broken(numbers()));
class Bare { *[Symbol.iterator]() { let n = 0; while (true) { console.log("bare", n); yield n++; } } }
for (const value of new Bare()) if (value === 1) break;
anyWalk(new Bare());
function either(values: Set<any> | any[] | Generator<number>): void { for (const value of values) { console.log("either", value); if (value === 1) return; } }
either(numbers()); either(new Set<any>([0, 1, 2])); either([1, 2]);
function empty(values: any): void { for (const value of values) console.log(value); console.log("end"); }
empty([]); empty(""); empty(new Map());
