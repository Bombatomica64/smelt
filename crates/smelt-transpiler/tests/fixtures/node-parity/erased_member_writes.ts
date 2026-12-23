export {};
let shared: any = undefined;
const text = (e: unknown): string => (e as Error).name + ": " + (e as Error).message;
let log: string[] = [];
function side(n: number): number { log.push("side" + n); return n; }
function field(v: any): string { try { v.someName = side(1); return "wrote"; } catch (e) { return text(e) + " " + log.length; } }
function index(v: any, k: any): string { try { v[k] = side(2); return "wrote"; } catch (e) { return text(e); } }
function del(v: any): string { try { return String(delete v.x); } catch (e) { return text(e); } }
function delk(v: any, k: string): string { try { return String(delete v[k]); } catch (e) { return text(e); } }
function asserted(v: any): string { try { (v as { seen: boolean }).seen = true; return "wrote"; } catch (e) { return text(e); } }
function deep(v: any): string { try { v.a.b = side(3); return "wrote"; } catch (e) { return text(e); } }
function global(): string { try { shared.x = side(4); return "wrote"; } catch (e) { return text(e); } }
function reads(v: any, w: any): string { try { v.x = w.y; return "wrote"; } catch (e) { return text(e); } }
function both(v: any): string { let out = "a"; try { out = "b"; v.x = 1; out = "c"; } catch { out += "!"; } finally { out += "f"; } return out; }
function plain(v: any): void { v.x = side(5); }
function outside(v: any): string { try { plain(v); return "wrote"; } catch (e) { return text(e); } }
for (const v of [undefined, null, 3, "ab", true, {}, [1]] as any[]) {
  console.log(field(v), "|", index(v, "k"), "|", index(v, 0), "|", index(v, "length"), "|", del(v), "|", delk(v, "q"), "|", asserted(v), "|", deep(v), "|", reads(v, undefined), "|", both(v), "|", outside(v));
}
console.log(global()); shared = null; console.log(global()); shared = {}; console.log(global(), shared.x);
console.log(log.length);
const sym = Symbol("tag");
console.log(index(undefined, sym), index(sym, "x"));
const o: any = {}; o.n = 1; o["m"] = 2; delete o.n; console.log(JSON.stringify(o));
let u: any; try { u.x = 1; } catch {} console.log(u);
try { console.log(Object.assign(u, { a: 1 })); } catch (e) { console.log(text(e)); }
{ const o: any = { a: 1 }; (o as { seen: boolean }).seen = true; (o as { n: number }).n = 1; (o as { n: number }).n += 2; (o as { n: number }).n++; const same = o; (same as { "k": string }).k = "z"; console.log(JSON.stringify(o)); }
