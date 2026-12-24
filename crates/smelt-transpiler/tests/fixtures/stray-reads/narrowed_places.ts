// A place a test narrowed, changed through a second name, used where only a
// number will do.
interface Plain { v: number | string }
interface Slot<T> { v: T | string }
type Entries = Record<string, number | string>;
function half(x: number): number { return x / 2; }
function report(name: string, run: () => number): void {
  try { console.log(name, run()); } catch (e) { console.log(name, (e as Error).name); }
}
function property(o: Plain, p: Plain): number { if (typeof o.v !== "number") return 0; p.v = "s"; return o.v * 2; }
function generic(o: Slot<number>, p: Slot<number>): number { if (typeof o.v !== "number") return 0; p.v = "s"; return o.v + 1; }
function element(o: (number | string)[], p: (number | string)[]): number { if (typeof o[0] !== "number") return 0; p[0] = "s"; const n: number = o[0]; return n; }
function entry(o: Entries, p: Entries): number { if (typeof o["k"] !== "number") return 0; p["k"] = "s"; return half(o["k"]); }
function caught(o: Plain, p: Plain): number { if (typeof o.v !== "number") return 0; p.v = "s"; try { return half(o.v); } catch (e) { return -1; } }
// The property of a literal, the item of a list and a variable without a type have
// the tested type too.
function literal(o: Plain, p: Plain): number { if (typeof o.v !== "number") return 0; p.v = "s"; return JSON.stringify({ a: o.v }).length; }
function list(o: Plain, p: Plain): number { if (typeof o.v !== "number") return 0; p.v = "s"; return [o.v].length; }
function variable(o: Plain, p: Plain): number { if (typeof o.v !== "number") return 0; p.v = "s"; const n = o.v; return n; }
interface Maybe { v?: number | string }
function choice(o: Maybe, p: Maybe): number { if (typeof o.v !== "number") return 0; p.v = "s"; return (o.v || 7) * 2; }
class Hidden {
  #v: number | string = 1;
  put(v: number | string): void { this.#v = v; }
  read(p: Hidden): number { if (typeof this.#v !== "number") return 0; p.put("s"); return this.#v * 2; }
}
{ const a: Plain = { v: 1 }; report("property", () => property({ v: 1 }, a)); a.v = 1; report("property", () => property(a, a)); }
{ const a: Slot<number> = { v: 1 }; report("generic", () => generic({ v: 1 }, a)); a.v = 1; report("generic", () => generic(a, a)); }
{ const a: (number | string)[] = [1]; report("element", () => element([1], a)); a[0] = 1; report("element", () => element(a, a)); }
{ const a: Entries = { k: 1 }; report("entry", () => entry({ k: 1 }, a)); a["k"] = 1; report("entry", () => entry(a, a)); }
{ const a: Plain = { v: 1 }; report("caught", () => caught({ v: 1 }, a)); a.v = 1; report("caught", () => caught(a, a)); }
for (const [name, run] of [["literal", literal], ["list", list], ["variable", variable]] as [string, (o: Plain, p: Plain) => number][]) {
  const a: Plain = { v: 1 };
  report(name, () => run({ v: 1 }, a)); a.v = 1; report(name, () => run(a, a));
}
{ const a = new Hidden(); report("private", () => new Hidden().read(a)); a.put(1); report("private", () => a.read(a)); }
{ const a: Maybe = { v: 1 }; report("choice", () => choice({ v: 1 }, a)); a.v = 1; report("choice", () => choice(a, a)); }
// Each use that throws, inside the `try` that catches it.
function own<T>(x: T): T { return x; }
function text(e: unknown): string { return e instanceof TypeError ? "TypeError" : "other"; }
function inside(o: Plain, p: Plain, m: Maybe, q: Maybe): void {
  const change = (): void => { p.v = "s"; q.v = "s"; };
  o.v = 1; change(); try { console.log("times", o.v * 2); } catch (e) { console.log("times", text(e)); }
  o.v = 1; change(); try { console.log("plus", o.v + 1); } catch (e) { console.log("plus", text(e)); }
  m.v = 1; change(); try { console.log("choice", (m.v || 7) * 2); } catch (e) { console.log("choice", text(e)); }
  o.v = 1; change(); try { const n: number = o.v; console.log("variable", n); } catch (e) { console.log("variable", text(e)); }
  o.v = 1; change(); try { console.log("argument", half(o.v)); } catch (e) { console.log("argument", text(e)); }
  o.v = 1; change(); try { console.log("inferred", own(o.v)); } catch (e) { console.log("inferred", text(e)); }
  o.v = 1; change(); try { console.log("method", o.v.toFixed(1)); } catch (e) { console.log("method", text(e)); }
  o.v = 1; change(); try { console.log("list", [o.v].length); } catch (e) { console.log("list", text(e)); }
  o.v = 1; change(); try { console.log("literal", JSON.stringify({ a: o.v })); } catch (e) { console.log("literal", text(e)); }
}
{ const a: Plain = { v: 1 }; const m: Maybe = { v: 1 }; inside(a, { v: 1 }, m, { v: 1 }); inside(a, a, m, m); }
