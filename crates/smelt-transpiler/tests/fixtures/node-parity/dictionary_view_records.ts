// A dictionary of records whose object holds a text, and a dictionary that becomes a record.
type Inner = { n: number };
type Holder = { a: Inner; b: Inner };
interface WideHolder { a: Inner | string; b: Inner }
function swap(o: WideHolder, v: Inner | string): void { o.a = v; }
type RD = Record<string, Inner>;
type RU = Record<string, Inner | number>;
function report(label: string, run: () => string): void {
  try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name); }
}
function printed(d: RD): string { console.log(d); return JSON.stringify(d); }
function cloned(d: RD): string { const c = structuredClone(d); console.log(c); return String(c.b.n); }
function removed(d: RD): string { delete d.a; return JSON.stringify(d) + String(d.b.n); }
function rewritten(d: RD): string { d.a = { n: 5 }; return JSON.stringify(d) + String(d.a.n); }
function keys(d: RD): string { return Object.keys(d).join() + String("a" in d); }
function wider(d: RU): string { console.log(d); return JSON.stringify(d); }
function handed(d: RD): string { const w: Record<string, Inner | string> = { ...d }; return typeof w.a + JSON.stringify(w); }
for (const v of [{ n: 7 }, "t"]) {
  const fresh = (): Holder => { const h: Holder = { a: { n: 1 }, b: { n: 2 } }; swap(h, v); return h; };
  report("printed", () => printed(fresh()));
  report("cloned", () => cloned(fresh()));
  report("removed", () => removed(fresh()));
  report("rewritten", () => rewritten(fresh()));
  report("keys", () => keys(fresh()));
  report("wider", () => wider(fresh()));
  report("handed", () => handed(fresh()));
}
type Num = { a: number; b: number };
interface Wide { a: number | string; b: number }
function rename(o: Wide): void { o.a = "s"; }
function through(o: Num): void { rename(o); }
report("literal", () => { const counts = { a: 1, b: 2 }; through(counts); return JSON.stringify(counts) + String(counts.b); });
report("dictionary", () => { const counts: Record<"a" | "b", number> = { a: 1, b: 2 }; through(counts); return JSON.stringify(counts) + Object.keys(counts).join(); });
