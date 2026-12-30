// A missing value looked for among the items of a list or a set, and the keys of a map.
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
type O = { n: number; s: string; b: boolean };
const miss = {} as O;
const ok: O = { n: 3, s: "t", b: true };
for (const [w, o] of [["miss", miss], ["ok", ok]] as [string, O][]) {
  const nums = [1, 3, 3], nans = [NaN, 3], texts = ["", "t", "t"], flags = [false, true];
  const mixed: (number | string)[] = [3, "t"], room: (number | undefined)[] = [undefined, 3];
  console.log(w, "includes", nums.includes(get(o, "n")), nans.includes(get(o, "n")), texts.includes(get(o, "s")), flags.includes(get(o, "b")), mixed.includes(get(o, "n")), room.includes(get(o, "n")));
  console.log(w, "includes from", nums.includes(get(o, "n"), 1), texts.includes(get(o, "s"), 2));
  console.log(w, "indexOf", nums.indexOf(get(o, "n")), nans.indexOf(get(o, "n")), texts.indexOf(get(o, "s")), flags.indexOf(get(o, "b")), mixed.indexOf(get(o, "s")), room.indexOf(get(o, "n")));
  console.log(w, "indexOf from", nums.indexOf(get(o, "n"), 2), texts.indexOf(get(o, "s"), 2));
  console.log(w, "lastIndexOf", nums.lastIndexOf(get(o, "n")), texts.lastIndexOf(get(o, "s")), flags.lastIndexOf(get(o, "b")), nums.lastIndexOf(get(o, "n"), 1));
  const ns = new Set(nums), ss = new Set(texts), bs = new Set(flags), nan = new Set([NaN]);
  console.log(w, "has", ns.has(get(o, "n")), ss.has(get(o, "s")), bs.has(get(o, "b")), nan.has(get(o, "n")));
  console.log(w, "delete", ns.delete(get(o, "n")), ss.delete(get(o, "s")), bs.delete(get(o, "b")), ns.size, ss.size, bs.size);
  const nm = new Map([[3, "x"], [NaN, "y"]]), sm = new Map([["", 1], ["t", 2]]), bm = new Map([[true, 1], [false, 2]]);
  console.log(w, "map has", nm.has(get(o, "n")), sm.has(get(o, "s")), bm.has(get(o, "b")));
  console.log(w, "map get", nm.get(get(o, "n")), sm.get(get(o, "s")), bm.get(get(o, "b")), nm.get(get(o, "n")) ?? "none");
  console.log(w, "map delete", nm.delete(get(o, "n")), sm.delete(get(o, "s")), bm.delete(get(o, "b")), nm.size, sm.size, bm.size);
}
