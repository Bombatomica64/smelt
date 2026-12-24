// `JSON.parse(..) as T` and `any as T` handed to each kind of method: a `null` arrives, and
// its first use as an object throws there.
interface Num { a: number; b: number }
class One { read(o: Num): number { return o.b; } static make(o: Num): number { return o.b; } }
class Two extends One { override read(o: Num): number { return super.read(JSON.parse(o.a ? "null" : "{}") as Num); } }
class Three { #get(o: Num): number { return o.b; } twice(o: Num): number { return this.#get(JSON.parse(o.a ? "null" : "{}") as Num); } }
class Four { read(o: Num): number { return o.b; } field = (o: Num): number => o.b; }
const none: any = JSON.parse("null"); const n: Num = { a: 1, b: 2 };
function run(label: string, f: () => unknown): void { try { console.log(label, f()); } catch (e) { console.log(label, (e as Error).message); } }
run("method", () => new One().read(JSON.parse("null") as Num));
run("any as", () => new One().read(none as Num));
run("any", () => new One().read(none));
run("value", () => new One().read(JSON.parse('{"a":1,"b":4}') as Num));
run("static", () => One.make(JSON.parse("null") as Num));
run("super", () => new Two().read(n));
run("private", () => new Three().twice(n));
run("field", () => new Four().field(JSON.parse("null") as Num));
run("plain", () => new Four().read(n));
run("optional", () => { const f: Four | undefined = none ?? new Four(); return f?.read(JSON.parse("null") as Num); });
