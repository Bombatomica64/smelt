interface Row { n: number; tag?: string }
interface Handler { name: string; run: (x: number) => number }
class Point { constructor(public x: number, public y: number) {} sum(): number { return this.x + this.y; } }
class Sub extends Point { z = 9; override sum(): number { return this.x + this.y + this.z; } }
class Store {
  rows: Row[] = [];
  last: Row | null = null;
  read(r: Row): number { return r.n; }
  push(r: Row): number { this.rows.push(r); return this.rows.length; }
  bump(r: Row): void { r.n += 10; r.tag = "bumped"; }
  echo(r: Row): Row { return r; }
  keep(r: Row | null): string { this.last = r; return r === null ? "null" : "row " + r.n; }
  maybe(r?: Row): string { return r === undefined ? "none" : "some " + r.n; }
  call(h: Handler): number { return h.run(4); }
  sum(p: Point): number { return p.sum(); }
  move(p: Point): void { p.x = 100; }
  all(rs: Row[]): number { rs.push({ n: 7 }); rs[0].n = 50; return rs.length; }
  dict(d: Record<string, Row>): string { d["added"] = { n: 3 }; return Object.keys(d).join(); }
  map(m: Map<string, Row>): number { m.set("k2", { n: 2 }); return m.size; }
  set(s: Set<Row>): number { return s.size; }
  pair(p: [Row, number]): number { return p[0].n + p[1]; }
  each(cb: (r: Row, i: number) => Row): number { return cb({ n: 5 }, 1).n; }
  rest(...rs: Row[]): number { let t = 0; for (const r of rs) t += r.n; return t; }
  when(d: Date): number { return d.getTime(); }
  big(b: bigint): string { return String(b + 1n); }
  either(v: Row | string): string { return typeof v === "string" ? v : "row" + v.n; }
}
function t(name: string, f: () => unknown): void {
  try { console.log(name, f()); } catch (e) { console.log(name, "threw", (e as Error).message); }
}
const store = new Store();
const s: any = store;
const r: Row = { n: 1 };
const seen: unknown = r;
t("read", () => s.read(r));
t("push", () => s.push(r));
t("same", () => store.rows[0] === r);
t("same erased", () => seen === store.rows[0]);
r.n = 2;
t("caller write", () => store.rows[0].n);
t("bump", () => s.bump(r));
t("bumped", () => r.n + " " + r.tag);
t("echo", () => s.echo(r) === r);
t("keep", () => s.keep(r));
t("kept", () => store.last === r);
t("keep null", () => s.keep(null));
t("maybe", () => s.maybe());
t("maybe r", () => s.maybe(r));
const h: Handler = { name: "h", run: (x) => x * 2 };
t("call", () => s.call(h));
t("call literal", () => s.call({ name: "l", run: (x: number) => x + 1 }));
const p = new Point(1, 2);
t("sum", () => s.sum(p));
t("sub", () => s.sum(new Sub(1, 2)));
t("move", () => { s.move(p); return p.x; });
const rows: Row[] = [{ n: 1 }];
t("all", () => s.all(rows));
t("rows", () => rows.length + " " + rows[0].n);
const d: Record<string, Row> = { a: { n: 1 } };
t("dict", () => s.dict(d));
t("dict after", () => Object.keys(d).join());
const m = new Map<string, Row>([["k", { n: 1 }]]);
t("map", () => s.map(m));
t("map after", () => m.size);
t("set", () => s.set(new Set<Row>([r])));
t("pair", () => s.pair([r, 3]));
t("each", () => s.each((q: Row, i: number) => ({ n: q.n + i })));
t("rest", () => s.rest(r, { n: 1 }, { n: 2 }));
t("date", () => s.when(new Date(5)));
t("big", () => s.big(4n));
t("either", () => s.either("x") + s.either(r));
t("plain object", () => { const o: any = { n: 30 }; s.push(o); o.n = 31; return store.rows[1].n; });
