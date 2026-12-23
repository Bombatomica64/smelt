// `&&` and `||` between booleans evaluate the right side only when it decides.
let ran: string[] = [];
function side(name: string, answer: boolean): boolean { ran.push(name); return answer; }
interface Named { name: string; flag: boolean }
function view(x: unknown): boolean { const named = x as Named; return named && side("view", true); }
function viewRead(x: unknown): boolean { const named = x as Named; return named && !!named.name; }
function viewIf(x: unknown): string { const named = x as Named; if (named && named.name) return "yes"; return "no"; }
function both(a: boolean): boolean { return a && side("and", true); }
function either(a: boolean): boolean { return a || side("or", false); }
function cond(a: boolean, v: any): string { if (a && v.x) return "yes"; return "no"; }
function condOr(a: boolean, v: any): string { if (a || v.x) return "yes"; return "no"; }
function nested(a: boolean, v: any): boolean { return a && (v.x === 1 || side("nested", true)); }
function compare(a: boolean, v: any): boolean { return a && v.x > 0; }
function loop(v: any): number { let n = 0; while (n < 3 && v.x > n) n += 1; return n; }
function guarded(a: boolean, v: any): string { try { return String(a && v.x === 1); } catch (e) { return (e as Error).message; } }
function viewGuarded(x: unknown): string { const named = x as Named; try { return String(named && !!named.name); } catch (e) { return (e as Error).message; } }
function report(label: string, run: () => unknown): void {
  ran = [];
  let out = "";
  try { out = String(run()); } catch (e) { out = (e as Error).message; }
  console.log(label, out, ran.join());
}
for (const v of [null, undefined, { x: 1, name: "n", flag: true }] as any[]) {
  report("view", () => (view(v) ? "t" : "f")); report("viewRead", () => (viewRead(v) ? "t" : "f")); report("viewIf", () => viewIf(v));
  report("viewGuarded", () => viewGuarded(v ?? undefined) === "true");
  for (const a of [true, false]) {
    report("both", () => both(a)); report("either", () => either(a)); report("cond", () => cond(a, v)); report("condOr", () => condOr(a, v));
    report("nested", () => nested(a, v)); report("compare", () => compare(a, v)); report("guarded", () => guarded(a, v));
  }
  report("loop", () => loop(v));
}
