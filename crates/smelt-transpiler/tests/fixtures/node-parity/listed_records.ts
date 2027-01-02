// Objects that own what their type declares: each list is the properties, written out.
type Totals = { food: number; rent: number };
type Mixed = { id: number; name: string; tags: string[] };
type Options = { depth: number; label?: string; limit?: number };
type Indexed = { b: string; 10: string; 2: string; "01": string; a: string };
type Inner = { n: number };
type Pair = { one: Inner; two: Inner };
type Box<T> = { first: T; second: T };
interface Base { kind: string }
interface Shape extends Base { sides: number }
type Settings = Pick<Mixed, "id" | "name">;

function total(t: Totals): number { return Object.values(t).reduce((sum, n) => sum + n, 0); }
function rows(t: Totals): string[] { return Object.entries(t).map(([key, n]) => `${key}: ${n.toFixed(1)}`); }
function present(o: Options): string { return Object.keys(o).join("|"); }
function listed(o: Options): (string | number | undefined)[] { return Object.values(o); }
function sorted(t: Totals): number[] { return Object.values(t).sort((a, b) => b - a); }
function swapped<T>(box: Box<T>): T[] { return Object.values(box).reverse(); }

let made = 0;
function make(): Totals { made++; return { food: made, rent: made * 2 }; }

const totals: Totals = { food: 12.5, rent: 700 };
console.log(total(totals), rows(totals), sorted(totals));
console.log(Object.values(make()), Object.entries(make()), Object.keys(make()), made);
for (const value of Object.values({ id: 1, name: "a", tags: ["t"] } as Mixed)) {
  console.log(typeof value === "string" ? value.toUpperCase() : typeof value === "number" ? value + 1 : value.length);
}
const mixed: Mixed = { id: 7, name: "seven", tags: [] };
(Object.values(mixed)[2] as string[]).push("added");
console.log(mixed.tags, Object.entries(mixed));
console.log(present({ depth: 1 }), present({ depth: 1, limit: 2 }), present({ depth: 1, label: undefined }));
const options: Options = { depth: 1, label: undefined };
console.log(listed(options), Object.entries(options));
options.label = "now"; console.log(listed(options));
delete options.label; console.log(listed(options), Object.keys(options).length);
const indexed: Indexed = { b: "b", 10: "ten", 2: "two", "01": "one", a: "a" };
console.log(Object.keys(indexed), Object.values(indexed).join());
const pair: Pair = { one: { n: 1 }, two: { n: 2 } };
for (const inner of Object.values(pair)) inner.n += 10;
console.log(pair, Object.values(pair)[0] === pair.one);
console.log(swapped({ first: "x", second: "y" }), swapped({ first: 1, second: 2 }));
const shape: Shape = { kind: "square", sides: 4 };
console.log(Object.keys(shape).sort(), Object.values(shape).length);
const settings: Settings = { id: 3, name: "three" };
console.log(Object.getOwnPropertyNames(settings), Object.entries(settings));
console.log(Object.keys(totals).map((key) => totals[key as keyof Totals]), Object.keys(totals).includes("rent"));
class Report { lines: string[] = []; last: number[] = []; take(t: Totals) { this.last = Object.values(t); this.lines = Object.keys(t); } }
const report = new Report(); report.take(totals); report.last.push(1);
console.log(report.last, report.lines, total(totals));
type Empty = {}; const empty: Empty = {}; console.log(Object.keys(empty).length, Object.keys(empty));
type Handlers = { open: () => string; close: () => string };
const handlers: Handlers = { open: () => "opened", close: () => "closed" };
for (const [name, run] of Object.entries(handlers)) console.log(name, run());
type Live = { readonly size: number; base: number };
const live: Live = { get size() { return this.base * 2; }, base: 4 };
console.log(Object.values(live)); live.base = 5; console.log(Object.values(live), Object.entries(live));
const nothing: Totals | undefined = made > 100 ? totals : undefined;
console.log(nothing ? Object.values(nothing) : "none", made > 1 ? Object.values(make()) : [], made);
