// A union's arm that is a view of another record keeps what the record's own
// property cannot hold, as the view itself does.
interface Pt { v: number; tag: string }
interface Wide { v: number | string; tag: string }
interface Loose { v?: number | string; tag: string }
interface Other { v: number | string; other: boolean }
interface Gone { v?: string; k?: number }

function setWide(o: Wide | Other, next: number | string): void { o.v = next; }
function setByKey(o: Wide | Other, key: "v", next: number | string): void { o[key] = next; }
function setKey(o: Wide, key: "v" | "tag", next: string): void { o[key] = next; }
function drop(o: Loose | Gone): boolean { return delete o.v; }
function typed(p: Pt): number { return p.v; }
function report(p: Pt): string {
  try { return String(typed(p)); } catch (error) { return error instanceof TypeError ? "TypeError" : "other"; }
}

const p: Pt = { v: 1, tag: "p" };
const w: Wide = p;
setWide(w, 2);
console.log(report(p), w.v);
setWide(w, "s");
console.log(w.v, JSON.stringify(p));
console.log(report(p));
setWide(w, 3);
console.log(report(p), w.v);
setByKey(w, "v", "k");
console.log(w.v, report(p));
setKey(w, "v", "m");
setKey(w, "tag", "t");
console.log(w.v, report(p), p.tag);
p.v = 4;
console.log(report(p), w.v);
const other: Other = { v: 1, other: true };
setWide(other, "o");
console.log(other.v);

const q: Pt = { v: 1, tag: "q" };
const loose: Loose = q;
console.log(drop(loose), "v" in loose, JSON.stringify(q), report(q));
loose.v = 6;
console.log(report(q), JSON.stringify(q));
