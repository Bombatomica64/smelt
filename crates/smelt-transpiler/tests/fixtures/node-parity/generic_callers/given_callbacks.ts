interface Parcel { id: number; to: string }
interface Crop { kind: string; rows: number[] }
const parcels: Parcel[] = [{ id: 1, to: "Rome" }, { id: 2, to: "Oslo" }, { id: 3, to: "Rome" }];
const crops: Crop[] = [{ kind: "rye", rows: [1, 2] }, { kind: "oat", rows: [3] }];

function distinct<T, K extends string | number>(items: readonly T[], keyOf?: (item: T) => K): T[] {
  const seen = new Set<K | T>();
  const kept: T[] = [];
  for (const item of items) {
    const key = keyOf ? keyOf(item) : item;
    if (seen.has(key)) continue;
    seen.add(key);
    kept.push(item);
  }
  return kept;
}
function largest<T>(items: readonly T[], measure?: (item: T) => number): T | null {
  let best: T | null = null;
  let top = -Infinity;
  for (const item of items) {
    const size = measure ? measure(item) : Number(item);
    if (size > top) { top = size; best = item; }
  }
  return best;
}
function relay<T>(items: readonly T[], measure?: (item: T) => number): T | null {
  return largest(items, measure);
}
function flip<T>(items: readonly T[], item: T, keyOf?: ((item: T, at: number) => string | number) | null): T[] {
  const at = items.findIndex((held, n) => keyOf ? keyOf(held, n) === keyOf(item, n) : held === item);
  return at < 0 ? [...items, item] : items.filter((_, n) => n !== at);
}
function indexed<T, V = T>(items: readonly T[], valueOf: (item: T) => V = item => item as unknown as V): V[] {
  return items.map(item => valueOf(item));
}
function passes<T>(value: T, tests: ReadonlyArray<(value: T) => boolean>): boolean {
  return tests.every(test => test(value));
}
class Watch<T> {
  readonly seen: T[] = [];
  heard: ((value: T) => void) | undefined;
  tell(value: T): void { this.seen.push(value); this.heard?.(value); }
}
function watch<T>(first: T, heard?: (value: T) => void): Watch<T> {
  const made = new Watch<T>();
  made.heard = heard;
  made.tell(first);
  return made;
}

console.log(distinct(parcels, p => p.to).map(p => p.id), distinct([1, 2, 2, 1]), distinct(["a", "b", "a"], undefined));
console.log(distinct(parcels).length, distinct(crops, c => c.rows.length)[0] === crops[0]);
console.log(largest(parcels, p => p.id)?.to, largest(crops, c => c.rows.length) === crops[0], largest([3, 9, 4]), largest([] as number[]));
console.log(relay(parcels, p => -p.id)?.id, relay([5, 6]), relay(crops) === null);
console.log(flip(parcels, parcels[1]).length, flip(parcels, { id: 9, to: "Oslo" }, p => p.to).map(p => p.id), flip([1, 2], 3), flip(["x"], "x", null));
console.log(indexed(parcels, p => p.to), indexed(crops)[1] === crops[1], indexed([1, 2]));
const isRoman = (p: Parcel) => p.to === "Rome";
console.log(passes(parcels[0], [isRoman, p => p.id < 2]), passes(parcels[1], [isRoman]), passes(4, []));
const log: string[] = [];
const hears = (p: Parcel) => { log.push(p.to); };
const w = watch(parcels[1], hears);
w.tell(parcels[2]);
console.log(log, w.heard === hears, w.seen[0] === parcels[1], watch(7).heard, watch("q").seen);
const wild: any = JSON.parse('[{"id":4,"to":"Bari"},{"id":5,"to":"Bari"}]');
console.log(distinct(wild, (p: any) => p.to).length, distinct(wild).length, largest(wild, (p: any) => p.id).to);
try { distinct(parcels, p => { if (p.id > 1) throw new RangeError("at " + p.id); return p.to; }); } catch (e) { console.log((e as Error).name, (e as Error).message); }
function hook<T>(first: T, hooks: ((value: T) => void)[], more?: ((value: T) => void)[]): number {
  hooks.push(value => { log.push("late " + String(value)); });
  for (const each of [...hooks, ...(more ?? [])]) each(first);
  return hooks.length;
}
const hooks: ((n: number) => void)[] = [n => { log.push("n" + n); }];
console.log(hook(3, hooks), hook(4, hooks, hooks), hooks.length, log.slice(2));
