// Every read below is in the `try` that has to catch it.
type Num = { a: number; b: number };
interface Wide { a: number | string; b: number }
function rename(o: Wide): void { o.a = "s"; }
type D = Record<string, number>;
function why(e: unknown): string { return (e as Error).name + ": " + (e as Error).message; }
function direct(d: D): string { try { return String(d.a + 1); } catch (e) { return why(e); } }
function computed(d: D, k: string): string { try { const v = d[k]; return String(v * 2); } catch (e) { return why(e); } }
function values(d: D): string { try { let sum = 0; for (const v of Object.values(d)) sum += v; return String(sum); } catch (e) { return why(e); } }
function entries(d: D): string { try { let sum = 0; for (const [, v] of Object.entries(d)) sum += v; return String(sum); } catch (e) { return why(e); } }
function forin(d: D): string { try { let sum = 0; for (const k in d) sum += d[k]; return String(sum); } catch (e) { return why(e); } }
function fallback(d: D): string { try { return String(d.a ?? 0); } catch (e) { return why(e); } }
function spread(d: D): string { try { const c: D = { ...d }; return String(c.a); } catch (e) { return why(e); } }
function assign(d: D): string { try { const c: D = {}; Object.assign(c, d); return String(c.a); } catch (e) { return why(e); } }
function add(d: D): string { try { d.a += 1; return String(d.b); } catch (e) { return why(e); } }
function mapped(d: D): string { try { return Object.values(d).map((v) => v * 2).join(); } catch (e) { return why(e); } }
function finished(d: D): string { let log = ""; try { log += d.a; } catch { log += "caught"; } finally { log += " done"; } return log; }
function carried(d: D): string { try { return JSON.stringify(d); } catch (e) { return why(e); } }
for (const changed of [false, true]) {
  const n: Num = { a: 1, b: 2 };
  if (changed) rename(n);
  console.log(direct(n)); console.log(computed(n, "a")); console.log(computed(n, "b")); console.log(values(n)); console.log(entries(n));
  console.log(forin(n)); console.log(fallback(n)); console.log(spread(n)); console.log(assign(n)); console.log(mapped(n));
  console.log(finished(n)); console.log(carried(n)); console.log(add(n)); console.log(carried(n));
}
