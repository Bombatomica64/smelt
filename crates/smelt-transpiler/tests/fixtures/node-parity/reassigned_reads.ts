interface Wide { v: number | string }
interface Num { v: number }
function put(k: Num): void { k.v = 4; }
function report(label: string, run: () => unknown): void { try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name); } }
// Narrowed by an assignment, then changed through another name.
function text(o: Wide, k: Num): string { o.v = "li"; k.v = 4; return String(o.v); }
function template(o: Wide, k: Num): string { o.v = "li"; k.v = 4; return `${o.v}`; }
function logged(o: Wide, k: Num): string { o.v = "li"; k.v = 4; console.log(o.v); return ""; }
function same(o: Wide, k: Num): boolean { const was = o.v; o.v = "li"; k.v = 4; return o.v === was; }
function returned(o: Wide, k: Num): number | string { o.v = "li"; k.v = 4; return o.v; }
function called(o: Wide, k: Num): string { o.v = "li"; put(k); return String(o.v); }
function stored(o: Wide, k: Num): Wide { const w: Wide = { v: 0 }; o.v = "li"; k.v = 4; w.v = o.v; return w; }
// Unchanged in between.
function plain(o: Wide, k: Num): string { k.v = 4; o.v = "li"; return o.v + String(o.v); }
{ const n: Num = { v: 1 }; report("text", () => text(n, n)); }
{ const n: Num = { v: 1 }; report("template", () => template(n, n)); }
{ const n: Num = { v: 1 }; report("logged", () => logged(n, n)); }
{ const n: Num = { v: 1 }; report("same", () => same(n, n)); }
{ const n: Num = { v: 1 }; report("returned", () => returned(n, n)); }
{ const n: Num = { v: 1 }; report("called", () => called(n, n)); }
{ const n: Num = { v: 1 }; report("stored", () => stored(n, n)); }
{ const n: Num = { v: 1 }; report("plain", () => plain(n, n)); }
