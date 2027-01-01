class Plain extends Error {}
class Opt extends Error { constructor(m: string, c?: unknown) { super(m, { cause: c }); } }
class Lit extends Error { constructor(m: string) { super(m, {}); } }
class Base extends Error { constructor(m: string) { super(m); this.name = "Base"; } }
class Sub extends Base { code = 7; constructor(m: string) { super(m); this.name = "Sub"; } }
class Own extends Error { constructor(m: string) { super(m); this.stack = "own stack"; } }
class Getter extends Error { get name(): string { return "Gotten"; } }
class Field extends Error { name = "Fielded"; }
class Redeclared extends Error { stack: string = "redeclared"; }
const first = (e: Error) => (e.stack ?? "none").split("\n")[0];
const p = new Plain("p", { cause: 3 });
console.log(p.cause, "cause" in p, "cause" in new Plain("q"));
console.log("cause" in new Opt("o"), new Opt("o", 5).cause, "cause" in new Lit("l"));
console.log(first(new Sub("s")), first(new Base("b")), first(new Own("o")), first(new Getter("g")), first(new Field("f")));
console.log(new Sub("s").stack!.split("\n")[0], new Redeclared("r").stack);
const s: Error = new Sub("t"); console.log(first(s), Object.keys(s).join());
const e = new Error("x"); e.stack = undefined; console.log(e.stack, "stack" in e);
const d = new Error("x"); delete d.stack; console.log(d.stack, "stack" in d);
const n = new Error("m"); n.name = "Named"; console.log(first(n)); n.name = "Again"; console.log(first(n));
const u: unknown = new TypeError("u"); console.log((u as Error).stack?.startsWith("TypeError: u\n"));
const { message, stack } = new RangeError("d"); console.log(message, stack?.split("\n")[0]);
const c = structuredClone(new RangeError("clone")); console.log(c.stack?.split("\n")[0]);
const a: any = new Error("a"); console.log(a.stack.split("\n")[0], a["stack"].split("\n")[0], Reflect.get(a, "stack").split("\n")[0]);
const copy = { ...n, stack: n.stack!.split("\n")[0] }; console.log(copy);
Promise.any([Promise.reject(new Error("1"))]).catch((x: AggregateError) => console.log(first(x), x.errors.length));
Promise.reject(new Sub("async")).catch((x: unknown) => { if (x instanceof Error) console.log(first(x), "cause" in x); });
{
class G extends Error { get name(): string { return "Gotten"; } }
const g = new G("m");
console.log(g.name, String(g), g.stack!.split("\n")[0]);
const e: Error = g;
console.log(e.name, String(e));
class H extends G {}
console.log(new H("h").name);
class W extends Error { constructor(m: string) { super(m); this.name = "W"; } }
const w: Error = new W("w");
console.log(w.name, String(w), Object.keys(new W("k")).join(), Object.keys(g).length);
try { throw new H("t"); } catch (x) { if (x instanceof Error) console.log(x.name, x.message, x instanceof G); }
}
// Inside its constructor an error has a text already, and may give it up.
{
  class Asks extends Error { at: string; constructor(m: string) { super(m); this.at = typeof this.stack; } }
  class Drops extends Error { constructor(m: string) { super(m); this.stack = undefined; } }
  class Under extends Drops {}
  console.log(new Asks("a").at, new Drops("d").stack, new Under("u").stack);
}
// Options that are no object are none.
{
  class Implicit extends Error {}
  class Passes extends Error { constructor(m: string, o?: any) { super(m, o); } }
  const make: new (...given: any[]) => Error = Implicit;
  for (const o of [1, "cause", null, undefined, true, [], { cause: null }]) {
    console.log("cause" in new make("m", o), "cause" in new Passes("m", o), "cause" in new Error("m", o as ErrorOptions));
  }
}
