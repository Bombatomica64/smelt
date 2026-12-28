// A bound method takes its arguments the way the method does: what it changes is
// the caller's, and it answers, throws and settles as the method.
class Shelf {
  add(items: number[], item: number): number { items.push(item); return items.length; }
  each(items: number[], visit: (item: number) => void): void { items.forEach((item) => visit(item)); }
  all(items: number[], ...more: number[]): void { items.push(...more); }
  mark(names: Map<string, number>, seen: Set<string>, name: string): void { names.set(name, 1); seen.add(name); }
  put(table: Record<string, number>, name: string): void { table[name] = 9; }
}
class Low extends Shelf {}
class Pile<T> { stack(items: T[], item: T): T[] { items.unshift(item); return items; } }
const shelf = new Shelf();
const add = shelf.add.bind(shelf);
const stock = [1];
console.log(add(stock, 2), stock.join());
const each = shelf.each.bind(shelf);
each(stock, (item) => { console.log("item", item); });
const all = shelf.all.bind(shelf);
all(stock, 5, 6);
console.log(stock.join());
const names = new Map<string, number>();
const seen = new Set<string>();
const mark = shelf.mark.bind(shelf);
mark(names, seen, "a");
console.log(names.size, seen.has("a"));
const table: Record<string, number> = {};
const put = shelf.put.bind(shelf);
put(table, "k");
console.log(JSON.stringify(table));
const low = new Low();
const lower = low.add.bind(low);
console.log(lower(stock, 7), stock.length);
const pile = new Pile<string>();
const stack = pile.stack.bind(pile);
const words = ["b"];
console.log(stack(words, "a") === words, words.join());

class Clock {
  private offset = 100;
  readonly tick = (by: number): number => { this.offset += by; return this.offset; };
  read(): number { return this.offset; }
  check(limit: number): number { if (this.offset > limit) throw new RangeError(`over ${limit}`); return limit; }
  async later(by: number): Promise<number> { return this.offset + by; }
  greet(name: string, mark?: string): string { return `${name}${mark ?? "?"}`; }
}
const clock = new Clock();
const tick = clock.tick;
console.log(tick(1), clock.read(), clock.tick === tick, clock.read === clock.read);
const check = clock.check.bind(clock);
try { console.log(check(1000)); check(5); } catch (error) { console.log(error instanceof RangeError, (error as Error).message); }
const greet: (name: string) => string = clock.greet.bind(clock);
console.log(greet("a"), ["x", "y"].map((each) => clock.greet.bind(clock)(each, "!")).join());
clock.later.bind(clock)(2).then((value) => { console.log(value); });
