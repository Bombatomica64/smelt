interface Row { n: number }
class Box<T> {
  items: T[] = [];
  add(item: T): number { this.items.push(item); return this.items.length; }
  addRow(row: Row, item: T): number { this.items.push(item); return row.n; }
  has(item: T): boolean { return this.items[0] === item; }
  wrap(w: { value: T; label: string }): string { this.items.push(w.value); return w.label; }
}
class Base { seen: Row[] = []; note(r: Row): number { this.seen.push(r); return this.seen.length; } }
class Derived extends Base { extra(r: Row): boolean { return this.seen[0] === r; } }
class Tools { static last: Row | null = null; static keep(r: Row): void { Tools.last = r; } static read(r: Row): number { return r.n; } }
abstract class Shape { abstract scale(r: Row): number; }
class Sq extends Shape { scale(r: Row): number { r.n *= 2; return r.n; } }
function t(name: string, f: () => unknown): void {
  try { console.log(name, f()); } catch (e) { console.log(name, "threw", (e as Error).message); }
}
function run(o: any, key: string, ...args: unknown[]): unknown { return o[key](...args); }
const b = new Box<Row>();
const r: Row = { n: 1 };
t("add", () => run(b, "add", r));
t("same", () => b.items[0] === r);
r.n = 5;
t("write", () => b.items[0].n);
t("addRow", () => run(b, "addRow", r, r));
t("has", () => run(b, "has", r) + " " + run(b, "has", { n: 5 }));
t("wrap", () => run(b, "wrap", { value: r, label: "lab" }));
t("wrapped", () => b.items[2] === r);
const bn = new Box<number>();
t("num", () => run(bn, "add", 3));
t("num row", () => run(bn, "addRow", r, 4) + " " + bn.items.join());
const dv = new Derived();
t("inherited", () => run(dv, "note", r));
t("extra", () => run(dv, "extra", r));
const T: any = Tools;
t("static", () => T.read(r));
t("static keep", () => { T.keep(r); return Tools.last === r; });
const sq: Shape = new Sq();
t("abstract", () => run(sq, "scale", r) + " " + r.n);
const u: unknown = dv;
t("cast", () => (u as { note(r: Row): number }).note(r));
const bound = (dv as any).note.bind(dv);
t("bind", () => bound(r));
t("list of any", () => { const xs: any[] = [dv, b]; return xs[0].note(r) + xs[1].add(r); });
