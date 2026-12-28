interface Own { count: number; inner?: { n: number }; tag: string }
interface Wide { count: number | string | undefined; tag: string | number }
function spoil(w: Wide, v: number | string | undefined, t: string | number): void { w.count = v; w.tag = t; }
function look(o: Own | undefined): void {
  console.log(o?.count, typeof o?.count, o?.count === 1, o?.count ? "y" : "n", `${o?.tag}`, String(o?.count));
  const u: unknown = o?.count; const w: number | string | undefined = o?.count; console.log(u, w);
}
const p: Own = { count: 1, tag: "a" };
look(p); look(undefined); spoil(p, "five", 7); look(p); spoil(p, undefined, "b"); look(p);
const list: Own[] = [p, { count: 2, tag: "z" }]; spoil(list[1], "x", 3);
console.log(list.map((own) => typeof own.count).join(), list.filter((own) => own.count).length, list.some((own) => typeof own.tag === "number"));
for (const own of list) console.log(own.count, own["count"], own.tag);
class Holder { own: Own = { count: 3, tag: "h" }; describe(): string { return `${this.own.count}/${typeof this.own.count}`; } }
const h = new Holder(); console.log(h.describe()); spoil(h.own, "deep", "q"); console.log(h.describe(), h.own.count);
async function later(o: Own): Promise<unknown> { await Promise.resolve(); return o.count; }
later(h.own).then((v) => console.log("later", v));
function* each(o: Own): Generator<unknown> { yield o.count; yield typeof o.count; }
console.log([...each(h.own)]);
const f = (): unknown => h.own.count; console.log(f());
