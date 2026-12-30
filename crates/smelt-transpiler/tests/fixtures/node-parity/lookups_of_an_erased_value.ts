// A value of type `any` looked for among typed items and keys.
function got(o: any, k: string): any { return o[k]; }
type O = { n: number; s: string; b: boolean };
const miss = {} as O;
const ok: O = { n: 3, s: "t", b: true };
for (const [w, o] of [["miss", miss], ["ok", ok]] as [string, O][]) {
  const nums = [1, 3, 3], nans = [NaN, 3], texts = ["", "t", "t"], flags = [false, true];
  const mixed: (number | string)[] = [3, "t"], room: (number | undefined)[] = [undefined, 3];
  console.log(w, "includes", nums.includes(got(o, "n")), nans.includes(got(o, "n")), texts.includes(got(o, "s")), flags.includes(got(o, "b")), mixed.includes(got(o, "n")), room.includes(got(o, "n")));
  console.log(w, "includes from", nums.includes(got(o, "n"), 1), texts.includes(got(o, "s"), 2));
  console.log(w, "indexOf", nums.indexOf(got(o, "n")), nans.indexOf(got(o, "n")), texts.indexOf(got(o, "s")), flags.indexOf(got(o, "b")), mixed.indexOf(got(o, "s")), room.indexOf(got(o, "n")));
  console.log(w, "indexOf from", nums.indexOf(got(o, "n"), 2), texts.indexOf(got(o, "s"), 2));
  console.log(w, "lastIndexOf", nums.lastIndexOf(got(o, "n")), texts.lastIndexOf(got(o, "s")), flags.lastIndexOf(got(o, "b")), nums.lastIndexOf(got(o, "n"), 1));
  const ns = new Set(nums), ss = new Set(texts), bs = new Set(flags), nan = new Set([NaN]);
  console.log(w, "has", ns.has(got(o, "n")), ss.has(got(o, "s")), bs.has(got(o, "b")), nan.has(got(o, "n")));
  console.log(w, "delete", ns.delete(got(o, "n")), ss.delete(got(o, "s")), bs.delete(got(o, "b")), ns.size, ss.size, bs.size);
  const nm = new Map([[3, "x"], [NaN, "y"]]), sm = new Map([["", 1], ["t", 2]]), bm = new Map([[true, 1], [false, 2]]);
  console.log(w, "map has", nm.has(got(o, "n")), sm.has(got(o, "s")), bm.has(got(o, "b")));
  console.log(w, "map get", nm.get(got(o, "n")), sm.get(got(o, "s")), bm.get(got(o, "b")), nm.get(got(o, "n")) ?? "none");
  console.log(w, "map delete", nm.delete(got(o, "n")), sm.delete(got(o, "s")), bm.delete(got(o, "b")), nm.size, sm.size, bm.size);
}
