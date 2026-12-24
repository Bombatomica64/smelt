interface Pt { x: number }
class Tag { constructor(n: number) { this.n = n; } n: number; toString(): string { return "tag" + this.n; } }
interface Wide { v: Pt | number[] | Tag | string }
interface AsPt { v: Pt }
interface AsList { v: number[] }
interface AsTag { v: Tag }
function report(label: string, run: () => unknown): void { try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name); } }
// The declared type itself, with no narrowing.
function plain(u: Pt | number[] | Tag | string): string { return String(u) + `|${u}|` + ("" + u); }
report("plain", () => plain({ x: 1 }));
report("plain", () => plain([1, 2]));
report("plain", () => plain(new Tag(3)));
report("plain", () => plain("s"));
// Narrowed by an assignment, then changed through another name.
function byPt(o: Wide, k: AsPt): string { o.v = "li"; k.v = { x: 4 }; return String(o.v) + `|${o.v}|`; }
function byList(o: Wide, k: AsList): string { o.v = "li"; k.v = [4, 5]; return String(o.v) + `|${o.v}|`; }
function byTag(o: Wide, k: AsTag): string { o.v = "li"; k.v = new Tag(6); return String(o.v) + `|${o.v}|`; }
{ const n: AsPt = { v: { x: 1 } }; report("point", () => byPt(n, n)); }
{ const n: AsList = { v: [1] }; report("list", () => byList(n, n)); }
{ const n: AsTag = { v: new Tag(1) }; report("tag", () => byTag(n, n)); }
// Narrowed to an object, then changed to text or to another object.
interface AsText { v: string }
function toText(o: Wide, k: AsText): string { o.v = [1, 2]; k.v = "text"; return String(o.v) + `|${o.v}|`; }
function tagToText(o: Wide, k: AsText): string { o.v = new Tag(1); k.v = "text"; return String(o.v) + `|${o.v}|`; }
{ const n: AsText = { v: "a" }; report("list to text", () => toText(n, n)); }
{ const n: AsText = { v: "a" }; report("tag to text", () => tagToText(n, n)); }
function logged(o: Wide, k: AsText): void { o.v = [1, 2]; k.v = "text"; console.log(o.v); }
{ const n: AsText = { v: "a" }; logged(n, n); }
function eq(o: Wide, k: AsText): boolean { const l = [1]; o.v = l; k.v = "text"; return o.v === l; }
{ const n: AsText = { v: "a" }; report("list equality", () => eq(n, n)); }
