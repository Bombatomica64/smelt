// Every place a tuple literal takes its type from, for a tuple the program shares.
type Pair = [string, number];
const show = (where: string, pair: Pair): void => {
  console.log(where, typeof pair[0], typeof pair[1], pair.length, JSON.stringify(pair));
};
// Two names of one pair, changed through one of them: a pair is shared.
const first: Pair = ["first", 1];
const other = first;
other[1] += 1;
show("alias", first);

for (const pair of new Set<Pair>([["s", 9]])) show("set", pair);
for (const pair of new Set<[string, number]>([["s", 9], ["t", 10]])) show("inline set", pair);
const kept: Pair = ["k", 3];
for (const pair of new Set<Pair>([...[kept], ["s", 9]])) show("spread set", pair);
const annotated: Set<Pair> = new Set([["a", 1]]);
for (const pair of annotated) show("annotated set", pair);
const readonlySet: ReadonlySet<Pair> = new Set<Pair>([["r", 1]]);
for (const pair of readonlySet) show("readonly set", pair);

for (const [key, pair] of new Map<string, Pair>([["key", ["m", 4]]])) show("map " + key, pair);
const annotatedMap: Map<string, Pair> = new Map([["key", ["m", 5]]]);
for (const pair of annotatedMap.values()) show("annotated map", pair);
for (const [pair, value] of new Map<Pair, string>([[["mk", 6], "value"]])) show("map key " + value, pair);
const grown = new Map<Pair, Pair>();
grown.set(["gk", 7], ["gv", 8]);
for (const [key, value] of grown) { show("grown key", key); show("grown value", value); }
const members = new Set<Pair>();
members.add(["added", 11]);
for (const pair of members) show("added", pair);

class Box<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  put(value: T): void { this.value = value; }
}
const box = new Box<Pair>(["b", 12]);
show("generic class", box.value);
box.put(["put", 13]);
show("generic method", box.value);
class Holder {
  pair: Pair = ["field", 14];
  static shared: Pair = ["static", 15];
  constructor(pair?: Pair) { if (pair) this.pair = pair; }
}
show("field", new Holder().pair);
show("static", Holder.shared);
show("constructor", new Holder(["given", 16]).pair);

const make = (): Pair => ["made", 17];
function build(flag: boolean): Pair {
  if (flag) return ["yes", 18];
  return ["no", 19];
}
show("arrow", make());
show("return", build(true));
show("return", build(false));
const withDefault = (pair: Pair = ["default", 20]): Pair => pair;
show("default", withDefault());
const { inner = ["inner", 21] }: { inner?: Pair } = {};
show("pattern default", inner);
const [head = ["head", 22]]: Pair[] = [];
show("array pattern default", head);
const identity = <T>(value: T): T => value;
show("type argument", identity<Pair>(["identity", 23]));

const list: Pair[] = [];
list.push(["pushed", 24], ["also", 25]);
list.unshift(["unshifted", 26]);
list.splice(1, 0, ["spliced", 27]);
list[4] = ["stored", 28];
for (const pair of list) show("list", pair);
for (const pair of [...list, ["literal", 29] as Pair]) show("spread", pair);
const joined: Pair[] = [...list.slice(0, 1), ["joined", 30]];
for (const pair of joined) show("joined", pair);
for (const pair of list.slice(0, 1).concat([["concat", 31]])) show("concat", pair);
for (const pair of new Array<Pair>(1).fill(["filled", 32])) show("filled", pair);
for (const pair of Array.from<string, Pair>(["x"], (name) => [name, 33])) show("from", pair);
for (const pair of ["y"].map((name): Pair => [name, 34])) show("mapped", pair);
for (const pair of ["z"].map<Pair>((name) => [name, 35])) show("mapped", pair);
show("reduced", [1, 2].reduce<Pair>((all, item) => [all[0] + "r", all[1] + item], ["", 0]));

const flag = list.length > 2;
const chosen: Pair = flag ? ["chosen", 36] : ["not", 37];
show("conditional", chosen);
let maybe: Pair | undefined;
show("nullish", maybe ?? ["nullish", 38]);
show("or", maybe || ["or", 39]);
maybe ??= ["assigned", 40];
show("assigned", maybe);
maybe = ["again", 41];
show("again", maybe);
const nullable: Pair | null = flag ? ["nullable", 42] : null;
if (nullable) show("nullable", nullable);

const nested: [Pair, [Pair, string]] = [["n0", 43], [["n1", 44], "deep"]];
show("nested", nested[0]);
show("nested", nested[1][0]);
const record: { pair: Pair; pairs: Pair[]; by: Record<string, Pair> } = {
  pair: ["record", 45], pairs: [["in list", 46]], by: { a: ["by name", 47] },
};
show("record", record.pair);
show("record", record.pairs[0]);
show("record", record.by["a"]);
record.pair = ["replaced", 48];
show("record", record.pair);
show("satisfies", ["satisfies", 49] satisfies Pair);
show("asserted", ["asserted", 50] as Pair);
function* pairs(): Generator<Pair> { yield ["yielded", 51]; }
for (const pair of pairs()) show("generator", pair);
Promise.resolve<Pair>(["resolved", 52]).then((pair) => show("promise", pair));
const later = async (): Promise<Pair> => ["later", 53];
later().then((pair) => show("async", pair));
const rest = (...all: Pair[]): void => { for (const pair of all) show("rest", pair); };
rest(["rest", 54], ["more", 55]);

console.log(JSON.stringify(Object.fromEntries(new Set<[string, number]>([["s", 9]]))));
const set = new Set([["s", 9], ["t", 10]] as [string, number][]);
for (const pair of set) { const held = pair; held[1] += 1; console.log(typeof pair[0], typeof pair[1], pair[1]); }
const inferred = new Set([["s", 9] as [string, number]]);
for (const pair of inferred) console.log(typeof pair[0], typeof pair[1]);
const loose = new Set([["s", 9]]);
for (const item of loose) console.log(typeof item[0], typeof item[1], item.length);
