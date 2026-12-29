// Each kind of slot typed `{}`, by an alias, by an interface without members, or written out.
interface Marker {}
interface Tagged extends Marker {
  tag: string;
}
class Impl implements Marker {
  n = 1;
}
const marks: Marker[] = [1, "b", new Impl(), { tag: "t" }];
console.log(marks);
const tagged: Tagged = { tag: "q" };
const up: Marker = tagged;
console.log(up === tagged, (up as Tagged).tag);
tagged.tag = "w";
console.log((up as Tagged).tag, JSON.stringify(up));
interface Merged {}
interface Merged {
  late: number;
}
const g: Merged = { late: 2 };
console.log(g.late + 1);
interface Both {}
class Both {
  v = 3;
}
console.log(new Both().v + 1);
const ie: Marker = "ie";
console.log(ie);
const rec: Record<string, {}> = { a: 1, b: "s", c: { d: 1 } };
rec.e = [1];
console.log(rec, Object.values(rec).length);
const map = new Map<{}, {}>();
map.set(1, "one");
map.set("k", 2);
map.set(tagged, 3);
console.log(map.get(1), map.get("k"), map.get(tagged), map.size);
const set = new Set<{}>([1, "1", 1, tagged, tagged]);
console.log(set.size, set.has("1"), set.has(tagged));
const pair: [{}, {}] = [1, "x"];
console.log(pair, pair[0] === 1);
let opt: {} | undefined;
console.log(opt);
opt = 0;
console.log(opt, opt === undefined, opt === 0);
let nul: {} | null = null;
console.log(nul === null);
nul = "n";
console.log(nul);
function rest(...args: {}[]): string {
  return args.map(String).join("|");
}
console.log(rest(1, "a", true, [1, 2]));
function ret(n: number): {} {
  return n > 0 ? n : "neg";
}
console.log(ret(1), ret(-1));
async function later(): Promise<{}> {
  return 5;
}
later().then((v) => console.log("later", v));
const o: { slot: {}; maybe?: {} } = { slot: 1 };
o.slot = "s";
o.maybe = [0];
console.log(o, JSON.stringify(o));
try {
  throw 3 as {};
} catch (e) {
  console.log(e);
}
function kind(x: {}): string {
  switch (typeof x) {
    case "number":
      return "n" + (x + 1);
    case "string":
      return "s" + x.length;
    default:
      return x instanceof Date ? "date" : "other";
  }
}
console.log(kind(1), kind("ab"), kind(new Date(0)), kind({}));
const fresh: {} = {};
Object.assign(fresh, { later: 1 });
console.log(fresh, JSON.stringify(fresh));
const cb: (x: {}) => {} = (x) => x;
console.log(cb(1), cb("c"));
const held = (x: {}): {} => x;
const empty: {} = {};
const other: {} = empty;
console.log(empty === other, empty === held({}));
function local(): void {
  interface Here {}
  const here: Here = 4;
  console.log(here);
}
local();
interface Before { early: number }
interface Before {}
const before: Before = { early: 5 };
console.log(before.early + 1, before);
class Shape {
  side = 2;
}
interface Shape {}
const shape: Shape = new Shape();
console.log(shape.side + 1, shape);
