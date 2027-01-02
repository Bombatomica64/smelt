// What a console draws for values whose library type has no Rust type, alone and in
// every container, and what the same values become as text.
type Flat<A, D> = A extends ReadonlyArray<infer I> ? Flat<I, D> : A;
function one<T>(item: T): Flat<T, 1> { return item as Flat<T, 1>; }
function list<T>(items: T[]): Array<Flat<T, 1>> { return items as Array<Flat<T, 1>>; }
function pair<T>(item: T): [Flat<T, 1>, number] { return [item as Flat<T, 1>, 1]; }
function rec<T>(item: T): Record<string, Flat<T, 1>> { return { k: item as Flat<T, 1> }; }
function box<T>(item: T): { value: Flat<T, 1> } { return { value: item as Flat<T, 1> }; }
function map<T>(item: T): Map<string, Flat<T, 1>> { return new Map([["k", item as Flat<T, 1>]]); }
function set<T>(item: T): Set<Flat<T, 1>> { return new Set([item as Flat<T, 1>]); }
function maybe<T>(items: T[]): Array<Flat<T, 1>> | undefined { return items as Array<Flat<T, 1>>; }
function nested<T>(items: T[]): Array<Array<Flat<T, 1>>> { return [items as Array<Flat<T, 1>>]; }
function holes<T>(items: T[]): Array<Flat<T, 1> | undefined> { return [items[0] as Flat<T, 1>, undefined]; }
console.log(one(1), one("a"));
console.log(list([1, 2]), list(["a"]), list([true]));
console.log(pair(1), pair("a"));
console.log(rec(1), rec("a"));
console.log(box(1), box("a"));
console.log(map(1), set("a"));
console.log(maybe([1]), maybe(["a"]));
console.log(nested([1]), nested(["a"]));
console.log(holes([1]), holes(["a"]));
console.log(`${one(1)} ${list([1, 2])} ${pair("a")} ${box(1)} ${map(1)} ${maybe([1])} ${nested([[1, 2]])} ${holes([1])}`);
console.log(String(one("a")), String(list(["a", "b"])), String(pair("a")), String(maybe([1, 2])), String(nested([1, 2])), String(rec(1)));
console.log(list([1, 2]).join("-"), nested([1, 2]).join("-"), holes(["a"]).join("-"), pair("x").join("-"));
console.log("text " + list([1, 2]), "" + maybe(["z"]), "%s and %o", list([1]), 5);
console.log("%s|%o|%j", list([1]), list(["a"]), list([2]));
function flatten<T, D extends number = 1>(items: readonly T[], depth = 1 as D): Array<FlatArray<T[], D>> {
  const flat: Array<FlatArray<T[], D>> = [];
  for (const item of items) flat.push(item as FlatArray<T[], D>);
  return flat;
}
console.log(flatten([1, 2]), flatten(["a"]));
