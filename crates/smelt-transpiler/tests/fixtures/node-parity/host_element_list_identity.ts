// Lists of values the runtime models, mutated through erased slots.
function add<T>(items: T[], extra: T): () => number {
  void `${items[items.length]}`; // keeps T erased
  items.push(extra);
  return () => items.length;
}
function last(items: unknown[]): unknown { return items[items.length - 1]; }

const dates: Date[] = [new Date(0)];
const extra = new Date(5);
const count = add(dates, extra);
dates.push(new Date(9));
extra.setTime(77);
console.log("dates", count(), dates.length, dates[1] === extra, dates[1].getTime(), last(dates) === dates[2]);

const bigs: bigint[] = [1n];
const bigCount = add(bigs, 2n);
bigs.push(3n);
console.log("bigints", bigCount(), bigs.length, String(bigs[1] + bigs[2]));

const mark = Symbol("mark");
const symbols: symbol[] = [];
add(symbols, mark);
console.log("symbols", symbols.length, symbols[0] === mark);

const patterns: RegExp[] = [/a/];
add(patterns, /b+/);
console.log("patterns", patterns.length, patterns[1].test("abb"));

const maps: Map<string, number>[] = [];
const shared = new Map([["a", 1]]);
add(maps, shared);
shared.set("b", 2);
console.log("maps", maps.length, maps[0] === shared, maps[0].size);

const sets: Set<number>[] = [];
const group = new Set([1]);
add(sets, group);
group.add(2);
console.log("sets", sets.length, sets[0] === group, sets[0].size);

const bytes: Uint8Array[] = [];
const buffer = new Uint8Array(2);
add(bytes, buffer);
buffer[0] = 9;
console.log("bytes", bytes.length, bytes[0] === buffer, bytes[0][0]);
