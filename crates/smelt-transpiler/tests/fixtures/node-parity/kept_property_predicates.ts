interface Own { count: number; ok: boolean; tag: string }
interface Wide { count: number | string | undefined; ok: boolean | string; tag: string | number }
function spoil(w: Wide, v: number | string | undefined, k: boolean | string, t: string | number): void { w.count = v; w.ok = k; w.tag = t; }
const list: Own[] = [{ count: 1, ok: true, tag: "a" }, { count: 2, ok: false, tag: "z" }, { count: 0, ok: false, tag: "" }];
spoil(list[0], undefined, "", 0); spoil(list[1], "x", "yes", 3);
console.log(list.filter((o) => o.count).length, list.filter((o) => o.ok).length, list.filter((o) => { if (o.ok) return o.tag; return o.count; }).length);
console.log(list.find((o) => o.ok) === list[1], list.findIndex((o) => o.tag), list.every((o) => o.ok), list.some((o) => !o.ok));
console.log(list.filter((o) => o.ok && o.count).length, list.filter((o) => (o.ok ? o.count : o.tag)).length, list.filter((o) => o.count || o.tag).length);
