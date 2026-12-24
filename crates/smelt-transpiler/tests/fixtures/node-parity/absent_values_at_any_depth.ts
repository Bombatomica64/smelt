// The absent value of a nullable type argument, erased from a type that holds itself.
type Chain<T> = { k: "end"; last: T } | { k: "more"; v: T; rest: Chain<T> };
interface Entry<T> { v: T; next: Entry<T> | undefined }
interface Tree<T> { v: T; kids: Tree<T>[]; by: Map<string, Chain<T>> }
class Holder<T> {
  item: Chain<T>;
  all: Chain<T>[];
  constructor(item: Chain<T>, all: Chain<T>[]) { this.item = item; this.all = all; }
}
const n: Chain<number | null> = { k: "more", v: null, rest: { k: "more", v: null, rest: { k: "more", v: 1, rest: { k: "end", last: null } } } };
const u: Chain<number | undefined> = { k: "more", v: undefined, rest: { k: "more", v: undefined, rest: { k: "end", last: undefined } } };
const e: Entry<number | null> = { v: null, next: { v: null, next: { v: null, next: undefined } } };
const eu: Entry<number | undefined> = { v: undefined, next: { v: undefined, next: undefined } };
const t: Tree<string | null> = { v: null, kids: [{ v: null, kids: [{ v: null, kids: [], by: new Map() }], by: new Map() }], by: new Map() };
t.by.set("a", { k: "end", last: null });
console.log(JSON.stringify(n), JSON.stringify(u));
console.log(JSON.stringify(e), JSON.stringify(eu));
console.log(JSON.stringify(t));
console.log(JSON.stringify(new Holder(n, [n])), JSON.stringify(new Holder(u, [u])));
const seen: unknown[] = [n, u, e, eu];
for (const one of seen) console.log(JSON.stringify(one));
console.log(Object.entries(n).map(([k, v]) => k + ":" + JSON.stringify(v)).join(), Object.values(u).length);
console.log(n, u);
const lists: unknown = { chains: [n, u], byName: new Map([["e", e]]) };
console.log(lists, JSON.stringify([[n], [u]]));
const back = seen[0] as Chain<number | null>;
console.log(back === n, JSON.stringify(back));
