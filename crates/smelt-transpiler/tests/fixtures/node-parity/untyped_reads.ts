// Every kind of read of an untyped value at a declared type, from every kind of value.
type Row = { id: number; tags: string[] };
const show = (label: string, run: () => unknown) => { try { console.log(label, run()); } catch (error) { console.log(label, "throws", (error as Error).name); } };
const values: any[] = [1.5, "12", " x ", true, false, undefined, [1, 2], { a: 1 }, new Date(5000)];
function n(x: any): number { return x as number; }
for (const v of [1.5, -0, NaN]) show("number", () => n(v) + 1);
show("text", () => { const s: string = JSON.parse('"héllo\\ud83d"'); return s.length; });
for (const v of values) show("truth", () => { const b: any = v; return b ? "yes" : "no"; });
show("filter", () => (values as any).filter((x: any) => x).length);
const f: any = (a: number, b: string) => a + b;
show("function", () => { const g: (a: number, b: string) => string = f; return g(1, "b"); });
show("no function", () => { const h: any = 3; const g: (a: number) => number = h; return g(1); });
const raw: any = [1, 2, 3];
const xs: number[] = raw; xs.push(4); raw.push(5);
console.log(xs.length, raw.length, xs === raw, xs.reduce((a, b) => a + b, 0));
const back: unknown[] = raw; back.push("t"); console.log(raw.length, xs.length);
show("map entries", () => { const m: any = new Map([["a", 1], ["b", 2]]); const [first] = m; return first; });
show("set items", () => { const s: any = new Set([3, 4]); const [a, b] = s; return a + b; });
show("text items", () => { const s: any = "añ😀"; const [a, b, c] = s; return [a, b, c].join("|"); });
show("spread", () => { const s: any = "abc"; return [...s].map((c: string) => c.toUpperCase()).join(""); });
show("null list", () => { const l: any = null; const q: number[] = l; return q.length; });
show("list of number", () => { const l: any = 5; const [q] = l; return q; });
function* gen() { let i = 0; try { while (true) yield i++; } finally { console.log("closed"); } }
show("endless", () => { const g: any = gen(); const [a, b, c] = g; return a + b + c; });
const d: any = { one: 1, two: 2 };
const dict: Record<string, number> = d; dict.three = 3; d.four = 4;
console.log(Object.keys(dict).join(), Object.keys(d).join(), dict.four);
const u: Record<string, unknown> = d; u.five = "v"; console.log(d.five, Object.keys(u).length);
const rows: Row[] = JSON.parse('[{"id":1,"tags":["a","b"]},{"id":2,"tags":[]}]');
console.log(rows.map((r) => r.id + r.tags.join("+")).join(";"));
const nested: Record<string, Record<string, number[]>> = JSON.parse('{"a":{"b":[1,2]},"c":{}}');
console.log(nested.a.b.length, Object.keys(nested).join());
const row: Row = { id: 7, tags: ["z"] }; const seen: any = row; const rd: Record<string, unknown> = seen; rd.id = 8;
console.log(row.id, Object.keys(rd).join());
const getter: any = { get v() { return 42; }, w: 1 }; const gd: Record<string, number> = getter; console.log(gd.v, gd.w);
// A getter defined on an object that shows a typed record, on a plain one and through a proxy.
const shown = { id: 1, n: 2 };
const proxied: any = new Proxy({ id: 1, n: 2 } as any, { get(target: any, key) { return key === "x" ? 5 : target[key]; } });
for (const held of [shown, { id: 1, n: 2 }, proxied] as any[]) {
  if (held !== proxied) Object.defineProperty(held, "x", { get() { return 5; }, enumerable: true, configurable: true });
  const read: Record<string, number> = held; console.log(read.x, read.id, Object.keys(read).join());
  read.id = 9; console.log(held.id, held.x);
}
console.log(shown.id);
const zero: any = 0n, one: any = 3n;
show("bigint truth", () => [zero ? 1 : 0, one ? 1 : 0].join());
show("bigint filter", () => ([zero, one, 0, 1] as any).filter((x: any) => x).length);
show("some", () => ([zero] as any).some((x: any) => x));
const pick: any = { b: one }; const m: any = pick.b; console.log(typeof m);
const boxed: any = Object("hey"); show("boxed keys", () => Object.keys(boxed as Record<string, unknown>).join());
const bn: any = new Number(4); show("boxed truth", () => (bn ? "yes" : "no")); show("boxed sum", () => (bn as number) + 1);
class Box { static size = 3; static label = "b"; }
const k: any = Box; const kd: Record<string, unknown> = k; console.log(Object.keys(kd).join(), kd.size);
const kn: Record<string, number> = k; console.log(kn.size);
const opt: any | undefined = [one][0]; console.log(opt ? "t" : "f");
