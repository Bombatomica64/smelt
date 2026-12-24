// A place an assignment narrowed, changed through another name, used where only
// the narrow type will do.
interface Wide { v: number | string }
interface Num { v: number }
function returned(o: Wide, k: Num): string { o.v = "li"; k.v = 4; return o.v; }
function stored(o: Wide, k: Num): string { o.v = "li"; k.v = 4; const s: string = o.v; return s; }
function method(o: Wide, k: Num): string { o.v = "li"; k.v = 4; return o.v.toUpperCase(); }
function taken(s: string): string { return "took " + s; }
function argument(o: Wide, k: Num): string { o.v = "li"; k.v = 4; return taken(o.v); }
for (const run of [returned, stored, method, argument]) {
  const apart = run({ v: 1 }, { v: 1 });
  const one: Num = { v: 1 };
  try { console.log(run.name, apart, run(one, one)); } catch (e) { console.log(run.name, apart, (e as Error).name); }
}
