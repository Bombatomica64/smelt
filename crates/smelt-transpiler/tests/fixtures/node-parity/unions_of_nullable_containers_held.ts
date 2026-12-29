type SetOr = Set<number | null> | number | null;
type MapOr = Map<string, number | null> | string | null;
type ListOr = (number | undefined)[] | number | undefined;
type Plain = Set<number> | number | null;
function set(a: SetOr): number { if (a instanceof Set) { a.add(9); a.add(null); return a.size; } return a === null ? -1 : a; }
function map(a: MapOr): number { if (a instanceof Map) { a.set("z", null); return a.size; } return a === null ? -1 : a.length; }
function list(a: ListOr): number { if (Array.isArray(a)) { a.push(undefined); return a.length; } return a === undefined ? -1 : a; }
function plain(a: Plain): number { if (a instanceof Set) { a.add(9); return a.size; } return a === null ? -1 : a; }
const s = new Set<number | null>([1, null]), m = new Map<string, number | null>([["a", null]]), l: (number | undefined)[] = [1, undefined], p = new Set([1]);
console.log(set(s), s.size, s.has(9), s.has(null), set(4), set(null));
console.log(map(m), m.size, m.get("z"), map("text"), map(null));
console.log(list(l), l.length, list(4), list(undefined));
console.log(plain(p), p.size, plain(3), plain(null));
class Holder { set: SetOr = null; map: MapOr = null; list: ListOr; }
const h = new Holder();
console.log(h.set, h.map, h.list);
h.set = s; h.map = m; h.list = l;
if (h.set instanceof Set) { h.set.delete(1); console.log(h.set.size, s.size, h.set.has(null)); }
if (h.map instanceof Map) { h.map.set("q", 2); console.log(h.map.size, m.size, [...h.map.values()]); }
if (Array.isArray(h.list)) { h.list.push(8); console.log(h.list.length, l.length, h.list); }
const record: Record<string, SetOr> = { one: s, two: 2, none: null };
for (const key of Object.keys(record)) { const v = record[key]; console.log(key, v instanceof Set ? v.size : v); }
const made: { v: MapOr }[] = [{ v: m }, { v: "x" }, { v: null }];
for (const { v } of made) console.log(v instanceof Map ? [...v.keys()] : v, typeof v);
