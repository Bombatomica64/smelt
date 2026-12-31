// A closure that only its caller calls, which hands the caller's list to a function the caller gave: what that one
// leaves in the list is the caller's own, and the function keeps its type parameter. Where the closure is called here,
// or what fills the list is made in the program, an item may be missing.
type Row = { name: string };
type Fill<T> = (item: T, into: T[]) => void;
function watched<T>(fill: Fill<T>): (item: T, all: T[]) => string {
  return (item, all) => {
    fill(item, all);
    return item === undefined ? "absent" : "there";
  };
}
function watchedHere<T>(fill: Fill<T>, first: T): string {
  const all: T[] = [];
  const watch = (item: T, into: T[]): string => {
    fill(item, into);
    return item === undefined ? "absent" : "there";
  };
  const said = watch(first, all);
  return `${said} ${watch(all[all.length - 1]!, all)}`;
}
function eachHere<T>(items: T[], fill: Fill<T>): string {
  const said: string[] = [];
  items.forEach((item, at, all) => { if (at === 0) { fill(item, all); } said.push(item === undefined ? "absent" : "there"); });
  return said.join();
}
function leftHere<T>(fill: Fill<T>, first: T): string {
  const all: T[] = [first];
  const lend = (into: T[]): void => { fill(first, into); };
  lend(all);
  let said = "";
  for (const item of all) said += item === undefined ? "absent " : "there ";
  return said;
}
function watchedOwn<T>(others: T[]): (item: T, all: T[]) => string {
  const fill: Fill<T> = (_, into) => { into.push(others[99]!); };
  return (item, all) => {
    fill(item, all);
    return item === undefined ? "absent" : "there";
  };
}
function filler<U>(others: U[]): Fill<U> {
  return (_, into) => { into.push(others[99]!); };
}
function watchedMade<T>(others: T[]): (item: T, all: T[]) => string {
  const fill = filler(others);
  return (item, all) => {
    fill(item, all);
    return item === undefined ? "absent" : "there";
  };
}
interface Slot<T> { held: T }
class Stock<T> {
  items: T[];
  constructor(items: T[]) { this.items = items; }
  fill(into: Slot<T>): void { into.held = this.items[99]!; }
}
class Spare<T> {
  item: T;
  constructor(item: T) { this.item = item; }
  fill(into: Slot<T>): void { into.held = this.item; }
}
/** The filler is a method of the program, of one class or another. */
function watchedBy<T>(from: Stock<T> | Spare<T>): (item: T, slot: Slot<T>) => string {
  return (item, slot) => {
    from.fill(slot);
    return item === undefined ? "absent" : "there";
  };
}
function lastOf<T>(fill: Fill<T>): (item: T, all: T[]) => string {
  return (item, all) => {
    fill(item, all);
    const last = all[all.length - 1]!;
    return last === undefined ? "absent" : "there";
  };
}
function again<V>(others: V[], one: V): string {
  const watch = watched<V>((_, into) => { into.push(others[99]!); });
  const all: V[] = [];
  const said = watch(one, all);
  return `${said} ${watch(all[0]!, all)}`;
}
function againMade<V>(others: V[], one: V): string {
  const watch = watched(filler(others));
  const all: V[] = [];
  const said = watch(one, all);
  return `${said} ${watch(all[0]!, all)}`;
}
function againOwn<V>(others: V[], one: V): string {
  const watch = watchedOwn(others);
  const all: V[] = [];
  const said = watch(one, all);
  return `${said} ${watch(all[0]!, all)}`;
}
function againLast<V>(others: V[], one: V): string {
  const watch = lastOf(filler(others));
  return watch(one, []);
}
const row: Row = { name: "n" };
console.log(again(["a"], "b"), again([row], row), againMade(["a"], "b"), againMade([row], row));
console.log(againOwn(["a"], "b"), againOwn([row], row), againLast(["a"], "b"), againLast([row], row));
const loose: any = (_: unknown, into: unknown[]): void => { into[1] = undefined; };
console.log(watchedHere<string>(loose, "a"), eachHere<string>(["a", "b"], loose), leftHere<string>(loose, "a"));
const own = watchedOwn<any>([1]);
const seen: any[] = [];
console.log(own(1, seen), own(seen[0], seen));
const by = watchedBy<any>(new Stock<any>([1]));
const slot: Slot<any> = { held: 1 };
console.log(by(1, slot), by(slot.held, slot), watchedBy<any>(new Spare<any>("s"))("a", { held: "b" }));

// A callback that answers a record, given to a function that keeps its type parameter erased.
type Held<V> = { of: V };
function erasedAnswer<T>(key: (item: T, all: readonly T[]) => Held<T>): (item: T, all: readonly T[]) => T | null {
  const erased = key as (...given: any[]) => Held<T>;
  return (item, all) => (erased(item, all).of === item ? item : null);
}
const kinds: Held<number>[] = [{ of: 0 }, { of: 1 }];
const once = erasedAnswer<number>((item) => kinds[item % 2]!);
console.log([1, 2, 3, 4].map((item, _, all) => String(once(item, all))).join());
