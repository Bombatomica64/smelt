// A collection narrowed out of an optional union, changed in place.
export {};
function maybe(s: Set<number> | number[] | undefined): number {
  if (s instanceof Set) {
    s.add(2);
    s.delete(1);
    return s.size;
  }
  if (Array.isArray(s)) {
    s.push(9);
    s.sort();
    return s.length;
  }
  return -1;
}
const m = new Set([1, 3]);
const a = [4];
console.log(maybe(m), m, maybe(a), a, maybe(undefined));
function mp(v: Map<string, number> | string): number {
  if (v instanceof Map) {
    v.set("k", 5);
    v.delete("z");
    return v.size;
  }
  return v.length;
}
const mm = new Map([["z", 1]]);
console.log(mp(mm), mm, mp("abc"));
function both(v: Set<string> | Map<string, number> | null): void {
  if (v instanceof Set) v.add("q");
  else if (v) v.set("q", 1);
  if (v instanceof Set) v.clear();
  if (v instanceof Set) {
    v.add("r").add("t");
  }
}
const s1 = new Set<string>(["x"]);
both(s1);
both(mm);
both(null);
console.log(s1, mm);
interface Box {
  v: Set<number> | number[];
}
function inBox(b: Box): void {
  if (b.v instanceof Set) b.v.add(7);
  else b.v.push(7);
}
const bx: Box = { v: new Set([1]) };
inBox(bx);
console.log(bx.v);
bx.v = [1];
inBox(bx);
console.log(bx.v);
