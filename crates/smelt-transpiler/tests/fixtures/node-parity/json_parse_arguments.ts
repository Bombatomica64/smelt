// `JSON.parse(..)` straight into a parameter. An unchecked `null` can reach it,
// so the parameter has room for one, and the parsed value is decoded into that.
interface Num { a: number; b: number }
interface Opt { a: number; b?: number }
interface Unset { a: number; error?: undefined }
interface Seen { b?: number | null; c: string | null }
interface Unseen { d?: number | null; e: string | null | undefined; f?: Num | null }
type Shape = { kind: "a"; r: number } | { kind: "b"; w: number };

function run(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
function sum(o: Num): number { return o.a + o.b; }
function second(s: string, o: Num): string { return s + o.b; }
function maybe(o?: Num): string { return o ? "sum " + (o.a + o.b) : "none"; }
function tested(o: Num): boolean { return o ? true : false; }
function declared(o: Num | null | undefined): string { return o === null ? "null" : o === undefined ? "undefined" : "b" + o.b; }
function shape(s: Shape): string { return s.kind === "a" ? "r" + s.r : "w" + s.w; }
function keys(o: Opt): string { return ("b" in o) + " " + o.b; }
function unset(o: Unset): string { return o.a + " " + ("error" in o) + " " + o.error; }
function seen(o: Seen): string { return ("b" in o) + " " + o.b + " " + o.c; }
function unseen(o: Unseen): string { return o.d + " " + o.e + " " + (o.f ? o.f.b : o.f); }
function each(xs: (number | null | undefined)[]): string { return xs.map((x) => String(x)).join(); }
class Box {
  held: Num;
  constructor(held: Num) { this.held = held; }
  read(o: Num): number { return o.b + this.held.b; }
}

run("argument", () => sum(JSON.parse('{"a":1,"b":2}') as Num));
run("second", () => second("x", JSON.parse('{"a":1,"b":2}') as Num));
run("optional", () => maybe(JSON.parse('{"a":1,"b":2}') as Num));
run("type argument", () => sum(JSON.parse<Num>('{"a":3,"b":2}')));
run("no assertion", () => sum(JSON.parse('{"a":4,"b":2}')));
run("method", () => new Box(JSON.parse('{"a":1,"b":5}') as Num).read(JSON.parse('{"a":1,"b":2}') as Num));
run("union", () => shape(JSON.parse('{"kind":"b","w":7}') as Shape));
run("elements", () => (JSON.parse('[{"a":1,"b":2},{"a":3,"b":4}]') as Num[]).map((x) => sum(x)).join());
run("null used", () => sum(JSON.parse("null") as Num));
run("null, no assertion", () => sum(JSON.parse("null")));
run("null tested", () => tested(JSON.parse("null") as Num));
run("null optional", () => maybe(JSON.parse("null") as Num));
run("null method", () => new Box({ a: 1, b: 2 }).read(JSON.parse("null") as Num));
run("declared", () => declared(JSON.parse('{"a":1,"b":2}') as Num | null | undefined));
run("declared null", () => declared(JSON.parse("null") as Num | null | undefined));
run("keys", () => keys(JSON.parse('{"a":1}') as Opt) + " " + keys(JSON.parse('{"a":1,"b":5}') as Opt));
run("unset", () => unset(JSON.parse('{"a":1}') as Unset));
run("seen", () => seen(JSON.parse('{"b":null,"c":null}') as Seen) + ", " + seen(JSON.parse('{"c":"t"}') as Seen) + ", " + seen(JSON.parse('{"b":3,"c":"t"}') as Seen));
run("unseen", () => unseen(JSON.parse('{"d":null,"e":null,"f":null}') as Unseen) + ", " + unseen(JSON.parse("{}") as Unseen));
run("unseen held", () => unseen(JSON.parse('{"d":4,"e":"t","f":{"a":1,"b":6}}') as Unseen));
run("absent elements", () => each(JSON.parse("[1,null]") as (number | null | undefined)[]));
