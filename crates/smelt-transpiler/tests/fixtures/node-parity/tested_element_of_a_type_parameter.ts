// A read of an element whose type is a type parameter, tested by the code that reads it: the element may be missing
// whatever `T` is. The tests cover a class's parameter and a function's own, held in a variable or read in place.
type Named = { name: string };
class Shelf<T> {
  items: T[] = [];
  put(item: T): void { this.items.push(item); }
  has(at: number): boolean { return this.items[at] !== undefined; }
  loose(at: number): boolean { return this.items[at] == null; }
  isNull(at: number): boolean { return this.items[at] === null; }
  truthy(at: number): boolean { return !!this.items[at]; }
  kind(at: number): string { return typeof this.items[at]; }
  or(at: number, other: T): T { return this.items[at] ?? other; }
  local(at: number, other: T): T { const got = this.items[at]; if (!got) { return other; } return got; }
  nullLocal(at: number): string { const got = this.items[at]; return got === null ? "null" : got === undefined ? "undefined" : "value"; }
  last(): T { const got = this.items[this.items.length - 1]; if (got === undefined) { throw new Error("empty"); } return got; }
  needs(at: number): T {
    const found = this.items[at];
    if (found === undefined) throw new Error("nothing at " + at);
    return found;
  }
  whole(at: number): T { const got = this.items[at]; if (got !== undefined) { this.items.push(got); } return got; }
}
const show = <T>(shelf: Shelf<T>, item: T): void => {
  shelf.put(item);
  for (const at of [0, 3]) {
    console.log(shelf.has(at), shelf.loose(at), shelf.isNull(at), shelf.truthy(at), shelf.kind(at), shelf.nullLocal(at));
    console.log(shelf.or(at, item), shelf.local(at, item));
  }
  try { console.log(shelf.last()); } catch (error) { console.log((error as Error).message); }
};
show(new Shelf<string>(), "a");
show(new Shelf<string>(), "");
show(new Shelf<number>(), 0);
show(new Shelf<boolean>(), false);
show(new Shelf<Named>(), { name: "n" });
show(new Shelf<number[]>(), [1]);
show(new Shelf<string | undefined>(), undefined);
show(new Shelf<string | undefined>(), "u");
show(new Shelf<unknown>(), undefined);
const words = new Shelf<string>();
words.put("w");
console.log(words.whole(0), words.items.length);
function first<T>(items: T[]): T | string { const got = items[0]; return got === undefined ? "none" : got; }
function pick<T>(items: T[], at: number, make: () => T): T { let got = items[at]; if (got === undefined) { got = make(); items[at] = got; } return got; }
function count<T>(items: T[]): number { let i = 0; while (items[i] !== undefined) { i++; } return i; }
console.log(first(["a"]), first<string>([]), first<number[]>([]), pick<Named>([], 0, () => ({ name: "made" })), pick(["a"], 0, () => "b"), count(["a", "", "c"]), count<number[]>([[1]]));
const tried = (run: () => unknown): void => {
  try { console.log("got", run()); } catch (error) { console.log("threw", (error as Error).message); }
};
const some = new Shelf<string>();
some.put("a");
tried(() => some.needs(0));
tried(() => some.needs(9));
tried(() => new Shelf<string>().needs(9));
console.log(some.has(0), some.has(9));
const lists = new Shelf<number[]>();
lists.put([1]);
tried(() => lists.needs(0));
tried(() => lists.needs(9));
console.log(lists.has(9));
function plain<T>(items: T[], at: number): T {
  const found = items[at];
  if (found === undefined) throw new Error("nothing at " + at);
  return found;
}
tried(() => plain(["a"], 9));

// Handed on after the test to code that asks for itself: the function has a parameter of its own, or is made here.
function asked<T>(given: T): string { return given === undefined ? "absent" : "there"; }
function askedAgain<T>(items: T[], at: number): string {
  const got = items[at];
  const said = got === undefined ? "none" : "some";
  return `${said} ${asked(got)}`;
}
function askedInside<T>(items: T[], at: number): string {
  const say = (given: T): string => (given === undefined ? "absent" : "there");
  const got = items[at];
  const said = got === undefined ? "none" : "some";
  return `${said} ${say(got)}`;
}
console.log(askedAgain(["a"], 0), askedAgain(["a"], 5), askedAgain([[1]], 5));
console.log(askedInside(["a"], 0), askedInside(["a"], 5), askedInside([[1]], 5));

// Of a known type, handed on to a function whose parameter it alone decides: that is `string | undefined` there.
function same<T>(given: T): T { return given; }
function known(items: string[], at: number): string {
  const got = items[at];
  const said = got === undefined ? "none" : "some";
  return `${said} ${asked(got)} ${String(same(got))}`;
}
function knownRecord(items: Named[], at: number): string {
  const got = items[at];
  const said = got === undefined ? "none" : "some";
  const kept = same(got);
  return `${said} ${asked(got)} ${kept === undefined ? "lost" : kept.name}`;
}
console.log(known(["a"], 0), known(["a"], 5));
console.log(knownRecord([{ name: "n" }], 0), knownRecord([{ name: "n" }], 5));

// A type guard finds the value there as well as a comparison does, so the caller keeps its parameter.
function isObject(value?: unknown): value is object { return value !== null && (typeof value === "object" || typeof value === "function"); }
function holds<T extends Record<any, any>>(obj: T, ask: (value: T[keyof T]) => boolean): boolean { return obj !== undefined && Object.keys(obj).some((key) => ask(obj[key])); }
function findIn<T>(obj: T | null | undefined, ask?: (value: unknown) => boolean): string {
  if (!isObject(obj)) return "nothing";
  return holds(obj, ask ?? (() => true)) ? "found" : "empty";
}
console.log(findIn({ a: 1 }), findIn<{ a: number }>(undefined), findIn({}));

// A property that may be missing, handed on to a function that gives it back.
function handed<T>(items: Record<string, T>, key: string): string { return String(same(items[key])); }
console.log(handed({ k: "a" }, "k"), handed({ k: "a" }, "z"), handed({ k: 1 }, "z"));
