// When an erased read happens, how often, and which `catch` sees it throw.
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message); }
}
function guardAnd(v: any): boolean { return v && !!v.x; }
function guardOr(v: any): boolean { return !v || !!v.x; }
function ternary(v: any, on: boolean): unknown { return on ? v.x : "off"; }
function fallback(v: any, first: string | undefined): unknown { return first ?? v.x; }
function dflt(v: any, o: { q?: any }): unknown { const { q = v.x } = o; return q; }
function statement(v: any): string { v.x; return "after"; }
function unused(v: any): string { const got = v.x; return "after"; }
function ordered(v: any): string { const log: string[] = []; try { log.push("a"); const got = v.x; log.push("b" + String(got)); } catch { log.push("c"); } return log.join(); }
function loops(v: any): number { let n = 0; for (let i = 0; i < 3; i++) { if (i < 2) continue; if (v && v.x) n += 1; } return n; }
function bump(v: any): string { let i = 0; const got = v?.a.list[i++]; return String(got) + String(i); }
function bumpStmt(v: any): string { let i = 0; let got: any; got = v?.a.pick(i++, i++); return String(got) + String(i); }
function param(x?: any): unknown { return x.y; }
function destructured(v: any): unknown { const { x } = v; return x; }
function element(v: any): unknown { const [x] = v; return x; }
for (const v of [null, undefined, { x: 1, a: { list: [4, 5], pick: (p: number, q: number) => p + q } }] as any[]) {
  report("and", () => String(guardAnd(v)) === "true"); report("or", () => guardOr(v));
  report("ternary off", () => ternary(v, false)); report("ternary on", () => ternary(v, true));
  report("?? kept", () => fallback(v, "k")); report("?? taken", () => fallback(v, undefined));
  report("default kept", () => dflt(v, { q: 2 })); report("default taken", () => dflt(v, {}));
  report("statement", () => statement(v)); report("unused", () => unused(v)); report("ordered", () => ordered(v));
  report("loops", () => loops(v)); report("bump", () => bump(v)); report("bumpStmt", () => bumpStmt(v)); report("param", () => param(v));
}
let trace: string[] = [];
function side(tag: string): number { trace.push(tag); return 1; }
function two(p: any, q: any): string { return String(p) + String(q); }
function args(v: any): string { trace = []; try { return two(v.x, side("later")) + trace.join(); } catch { return "threw " + trace.join(); } }
function lit(v: any): string { trace = []; try { return String([v.x, side("later")]) + trace.join(); } catch { return "threw " + trace.join(); } }
function rec(v: any): string { trace = []; try { return JSON.stringify({ a: v.x, b: side("later") }) + trace.join(); } catch { return "threw " + trace.join(); } }
function innerTry(v: any): string { try { return "ok" + String(v["k"]) + String(v[0]); } catch (e) { return (e as Error).message; } finally { trace.push("f"); } }
function gen<T>(v: T): string { try { return typeof (v as any).x; } catch (e) { return (e as Error).message; } }
function pick(on: boolean): string { const xs = [1, 2, 3]; let i = 0; const got = on ? xs[i++] : 9; return String(got) + String(i); }
for (const v of [null, undefined, { x: 1, k: 2 }] as any[]) console.log(args(v), lit(v), rec(v), innerTry(v), gen(v));
console.log(pick(true), pick(false));
