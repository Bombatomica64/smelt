// What a guarded read is stored in: every kind of binding, inside a `try`.
type Item = { n: number };
function constant(v: any): string { try { const got = v.x; return String(got); } catch { return "c"; } }
function captured(v: any): string { try { let got = v.x; const next = () => { got += 1; return got; }; next(); return String(got) + String(next()); } catch { return "c"; } }
function readOnly(v: any): string { try { const got = v.x; const show = () => String(got); return show() + show(); } catch { return "c"; } }
function outer(v: any): string { let got: any = "before"; try { got = v.x; } catch { got += " caught"; } return String(got); }
function kept(v: any): string { let got: any = "before"; try { got = v.x; } catch { /* keeps the old value */ } return String(got); }
function reassigned(v: any): string { let got = 0; try { got = v.x; got = got + v.y; } catch { return "c" + String(got); } return String(got); }
function list(v: any): string { try { const xs = [v.x, 1]; xs.push(2); xs[0] = 9; return xs.join(); } catch { return "c"; } }
function numbers(v: any): string { try { const xs: number[] = [v.x, v.y]; xs.push(3); return String(xs.length) + xs.join(); } catch { return "c"; } }
function record(v: any): string { try { const item: Item = { n: v.x }; item.n += 1; return String(item.n); } catch { return "c"; } }
function field(v: any): string { const item: Item = { n: 1 }; try { item.n = v.x; } catch { return "c" + String(item.n); } return String(item.n); }
function element(v: any): string { const xs = [1, 2]; try { xs[v.at] = v.x; } catch { return "c" + xs.join(); } return xs.join(); }
function branch(v: any, on: boolean): string { try { const got = on ? v.x : "off"; return String(got); } catch { return "c"; } }
function loop(v: any): string { let sum = 0; for (let i = 0; i < 3; i++) { try { const got = v.x; if (i === 1) continue; sum += got; } catch { sum -= 1; } } return String(sum); }
function kind(v: any): string { try { const tag = typeof v.x; return tag; } catch { return "c"; } }
function text(v: any): string { try { const line = "x" + v.x + v.y; return line; } catch { return "c"; } }
function pair(v: any): string { try { const both: [any, any] = [v.x, v.y]; return String(both[1]) + String(both[0]); } catch { return "c"; } }
function destructured(v: any): string { try { const { x, y } = v; return String(x) + String(y); } catch { return "c"; } }
function rows(v: any): string { try { const all: number[][] = [[v.x], [2]]; all[0].push(5); return all.join("|"); } catch { return "c"; } }
function last(v: any): string { let seen = ""; try { seen = "in"; } finally { seen += "f"; } try { return seen + v.x; } finally { seen = ""; } }
async function later(v: any): Promise<string> { try { const got = v.x; await Promise.resolve(); return String(got) + String(v.y); } catch { return "c"; } }
async function awaited(v: any): Promise<string> { try { return String(await v.x); } catch { return "c"; } }
function* steps(v: any): Generator<unknown> { try { yield v.x; const y = v.y; yield y; } catch { yield "c"; } }
async function main(): Promise<void> {
  for (const v of [null, undefined, { x: 1, y: 2, at: 1 }] as any[]) {
    console.log(constant(v), captured(v), readOnly(v), outer(v), kept(v), reassigned(v), list(v), numbers(v), record(v), field(v), element(v));
    console.log(branch(v, true), branch(v, false), loop(v), kind(v), text(v), pair(v), destructured(v), rows(v));
    try { console.log(last(v)); } catch (e) { console.log((e as Error).message); }
    console.log(await later(v), await awaited(v), [...steps(v)].join());
  }
}
main();
