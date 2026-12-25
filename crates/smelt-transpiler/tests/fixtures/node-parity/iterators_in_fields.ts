class Track {
  private readonly names: string[] = ["x", "y", "z"];
  cursor: IterableIterator<string> = this.names.values();
  advance(): string { const step = this.cursor.next(); return step.done ? "end" : step.value; }
}
const track = new Track();
console.log(track.advance(), track.advance(), track.advance(), track.advance());
class Reader<T> {
  private source: Iterator<T>;
  private walk: Generator<T, string, number>;
  last?: IterableIterator<T>;
  constructor(private readonly items: T[]) { this.source = items[Symbol.iterator](); this.walk = this.run(); }
  private *run(): Generator<T, string, number> { let at = 0; while (at < this.items.length) at += yield this.items[at]; return "ran " + at; }
  next(): T | undefined { const step = this.source.next(); return step.done ? undefined : step.value; }
  step(by: number): T | string { return this.walk.next(by).value; }
}
const reader = new Reader([1, 2, 3, 4]);
console.log(reader.next(), reader.next(), reader.step(1), reader.step(2), reader.step(5), reader.last);
class Slow { feed: AsyncGenerator<number, void, unknown>; constructor() { this.feed = Slow.make(); } static async *make(): AsyncGenerator<number, void, unknown> { yield 1; yield 2; } }
interface Held { it: Iterator<number>; tag: string }
const held: Held = { it: [5, 6].values(), tag: "t" };
const again: Held = { ...held, tag: "u" };
console.log(held.it.next().value, again.it.next().value, again.it === held.it);
(async () => { for await (const n of new Slow().feed) console.log(n); })();
