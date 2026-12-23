// What ran before an absent receiver threw, seen by the caller.
const log: string[] = [];
const box = { n: 0 };
function side(name: string): string { log.push(name); return name; }
function two(a: any, b: any): string { return String(a) + String(b); }
function decl(v: any): string { const got = v.x; log.push("after"); return String(got); }
function declField(v: any): string { const got = v.x; box.n += 1; return String(got); }
function declCall(v: any): string { const got = v.x; side("after"); return String(got); }
function indexed(v: any, k: string): string { const got = v[k]; log.push("after"); return String(got); }
function length(v: any): string { const got = v.length; log.push("after"); return String(got); }
function chained(v: any): string { const got = v.a.b; log.push("after"); return String(got); }
function chainedLate(v: any): string { return two(v.x, side("late")); }
function lit(v: any): string { return JSON.stringify([v.x, side("late")]); }
function rec(v: any): string { return JSON.stringify({ a: v.x, b: side("late") }); }
function tmpl(v: any): string { return `${v.x} ${side("late")}`; }
function sum(v: any): string { return v.x + side("late"); }
function unused(v: any): string { const got = v.x; log.push("after"); return "unused"; }
function statement(v: any): string { v.x; log.push("after"); return "statement"; }
function reassigned(v: any): string { let got = v.x; v = { x: 5 }; log.push("after"); return String(got) + String(v.x); }
function pushed(v: any): string { const out: any[] = []; out.push(v.x, side("late")); return String(out.length); }
function stored(v: any): string { const o: { a: any } = { a: 1 }; o.a = v.x; log.push("after"); return String(o.a); }
function branch(v: any): string { const got = v.x; if (log.length > 100) return "no"; log.push("after"); return got ? "yes" : "none"; }
function loop(v: any): string { let n = 0; for (let i = 0; i < 3; i++) { log.push("i" + i); n += v.x; } return String(n); }
function generic<T>(v: T): string { const got = (v as any).x; log.push("after"); return String(got); }
function twoReads(v: any, w: any): string { const a = v.x; const b = w.y; log.push("after"); return String(a) + String(b); }
const rows: [string, (v: any) => string][] = [
  ["decl", decl], ["declField", declField], ["declCall", declCall], ["indexed", (v) => indexed(v, "x")], ["length", length],
  ["chained", chained], ["late", chainedLate], ["lit", lit], ["rec", rec], ["tmpl", tmpl], ["sum", sum], ["unused", unused],
  ["statement", statement], ["reassigned", reassigned], ["pushed", pushed], ["stored", stored], ["branch", branch], ["loop", loop],
  ["generic", generic], ["two", (v) => twoReads({ x: 1 }, v)],
];
for (const v of [null, undefined, { x: 1, a: { b: 2 }, length: 3 }, { x: 1, a: null }] as any[]) {
  for (const [name, run] of rows) {
    log.length = 0; box.n = 0;
    let out = "";
    try { out = run(v); } catch (e) { out = (e as Error).name + ": " + (e as Error).message; }
    console.log(name, out, log.join(), box.n);
  }
}
