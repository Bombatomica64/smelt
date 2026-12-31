// A `const` that holds a cast to a list, an object, a map or a function. `null` and
// `undefined` matter where the program uses it; until then it goes on.
interface P { q: number }
function len(row: any): number { const l = row.v as number[]; if (!row.v) return -1; return l.length; }
function big(row: any): number { const l = row.v as bigint; if (!row.v) return -1; return Number(l + 1n); }
function flag(row: any): string { const l = row.v as boolean; if (row.v === undefined) return "no"; return l ? "y" : "n"; }
function obj(row: any): number { const l = row.v as P; if (!row.v) return -1; return l.q; }
function dict(row: any): number { const l = row.v as Record<string, number>; if (!row.v) return -1; return l.q; }
function fn(row: any): number { const l = row.v as () => number; if (!row.v) return -1; return l(); }
function lit(row: any): string { const l = row.v as "a" | "b"; if (!row.v) return "no"; return l.toUpperCase(); }
function uni(row: any): string { const l = row.v as string | number; if (!row.v) return "no"; return String(l); }
function mp(row: any): number { const l = row.v as Map<string, number>; if (!row.v) return -1; return l.size; }
function dt(row: any): number { const l = row.v as Date; if (!row.v) return -1; return l.getTime(); }
function tup(row: any): number { const l = row.v as [number, string]; if (!row.v) return -1; return l[0]; }
function firstOf(row: any): number { const l = row.v as P[]; if (!row.v) return -1; return l[0].q; }
function cls(row: any): number { const l = row.v as Box; if (!row.v) return -1; return l.n; }
class Box { n = 4; }
const t = (name: string, f: (row: any) => unknown, ok: unknown): void => {
  for (const v of [null, undefined, ok]) { try { console.log(name, f({ v })); } catch (e) { console.log(name, (e as Error).message); } }
};
t("len", len, [1, 2]); t("big", big, 4n); t("flag", flag, true); t("obj", obj, { q: 3 }); t("dict", dict, { q: 3 }); t("fn", fn, () => 7);
t("lit", lit, "a"); t("uni", uni, 4); t("mp", mp, new Map([["a", 1]])); t("dt", dt, new Date(5)); t("tup", tup, [1, "a"]); t("firstOf", firstOf, [{ q: 2 }]); t("cls", cls, new Box());

// Used in loops, closures and branches, and written through both names.
function wr(row: any): string { const l = row.v as number[]; if (!row.v) return "-"; l.push(9); return JSON.stringify([row.v.length, l.length]); }
function before(row: any): string { const l = row.v as number[]; if (!row.v) return "-"; row.v.push(8); return JSON.stringify([row.v.length, l.length]); }
function swap(row: any): string { const l = row.v as number[]; if (!row.v) return "-"; row.v = [1]; return JSON.stringify([row.v.length, l.length]); }
function two(row: any, a: boolean): string { const l = row.v as number[]; if (!row.v) return "-"; if (a) l.push(1); if (row.w) l.push(2); return JSON.stringify([row.v, l]); }
function loop(row: any): string { const l = row.v as number[]; let n = 0; for (let i = 0; i < 3; i++) { if (row.v) n += l.push(i); } return JSON.stringify([n, row.v]); }
function same(row: any): boolean { const l = row.v as number[]; if (!row.v) return false; return l === row.v; }
function mapped(row: any): string { const m = row.m as Map<string, number>; if (!row.m) return "-"; m.set("z", 1); return String(row.m.size) + m.size; }
function objs(row: any): string { const o = row.o as P[]; if (!row.o) return "-"; o[0].q = 7; return JSON.stringify(row.o); }
function tried(row: any): string { const l = row.v as number[]; try { return String(l.length); } catch (e) { return e instanceof TypeError ? "TypeError" : "?"; } }
function kept(row: any): () => number { const l = row.v as number[]; return () => l.length; }
function both(row: any): number { const a = row.v as number[]; const b = row.o as P[]; return a.length + b.length; }
function fnv(row: any): number { const f = row.f as (n: number) => number; if (!row.f) return -1; return f(1) + f(2); }
function each(rows: any[]): number { let n = 0; for (const row of rows) { const l = row.v as number[]; if (!row.v) continue; for (const x of l) n += x; } return n; }
function nested(row: any): number { const l = row.v as number[]; let n = 0; for (let i = 0; i < l.length; i++) n += l[i]; return n; }
const fresh = (): any => ({ v: [1, 2, 3], w: 1, m: new Map([["a", 1]]), o: [{ q: 1 }], f: (n: number) => n * 2 });
const show = (name: string, run: () => unknown): void => { try { console.log(name, run()); } catch (e) { console.log(name, (e as Error).name); } };
for (const make of [fresh, (): any => ({}), (): any => ({ v: null, m: null, o: null, f: null })]) {
  show("wr", () => wr(make())); show("before", () => before(make())); show("swap", () => swap(make())); show("two", () => two(make(), true)); show("two0", () => two(make(), false));
  show("loop", () => loop(make())); show("same", () => same(make())); show("mapped", () => mapped(make())); show("objs", () => objs(make())); show("tried", () => tried(make()));
  show("kept", () => { const f = kept(make()); return "made"; }); show("kept1", () => kept(make())()); show("both", () => both(make())); show("fnv", () => fnv(make())); show("each", () => each([make(), make()])); show("nested", () => nested(make()));
}
class Ctx { res = "init"; }
const roundTrip = (value: unknown): unknown => value;
function written(value: unknown): boolean { const c = new Ctx(); const back = roundTrip(value ?? c) as Ctx; back.res = "new"; return back === c; }
console.log(written(undefined), written(new Ctx()));
