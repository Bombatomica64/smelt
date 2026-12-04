// A typed value handed to an `any` slot (a parameter, a variable, a field, an
// element of `any[]`) is the caller's object: writes, added and deleted keys,
// pushes and holes made through the slot are the caller's, and the slot holds
// the same object (`===`).

interface Point { x: number; label: string }
interface Opt { a?: number; b: string }
class Pt {
  x: number;
  constructor(x: number) { this.x = x; }
}

function setX(p: any): void { p.x = 200; }
function addKey(p: any): void { p.extra = true; }
function delKey(p: any): void { delete p.label; }
function fill(xs: any): void { xs.push(9); xs[5] = 7; }
function truncate(xs: any): void { xs.length = 1; }
function same(a: any, b: unknown): boolean { return a === b; }
function replaceFirst(xs: any): void { xs[0] = { x: 5, label: "new" }; }
function pushPoint(xs: any, p: Point): void { xs.push(p); }
function nested(o: any): void { o.pts[0].x = 8; o.pts.push({ x: 1, label: "n" }); }
function first(xs: any): unknown { return xs[0]; }

function main(): void {
  // Records and class instances: existing keys, identity.
  const p: Point = { x: 1, label: "a" };
  setX(p);
  const c = new Pt(1);
  setX(c);
  console.log(p.x, c.x, same(p, p), same(c, c));

  // New keys and deletes are the object's: JSON, keys and `in` agree.
  const k: Point = { x: 6, label: "k" };
  addKey(k);
  console.log(JSON.stringify(k), Object.keys(k).join(","), "extra" in k);
  delKey(k);
  console.log(JSON.stringify(k), "label" in k, "x" in k, "toString" in k);
  const o: Opt = { b: "x" };
  setX(o);
  (o as any).a = 5;
  console.log(JSON.stringify(o), Object.keys(o).join(","), "a" in o);
  const gone: Opt = { a: 1, b: "y" };
  delete (gone as any).a;
  console.log("a" in gone, JSON.stringify(gone));

  // Typed lists of primitives: push, holes, length.
  const nums: number[] = [1, 2, 3];
  fill(nums);
  console.log(nums.length, JSON.stringify(nums), 4 in nums, same(nums, nums));
  const strs: string[] = ["a", "b"];
  truncate(strs);
  console.log(strs.length, strs.join(","));

  // Typed lists of records: an element replaced or pushed through the slot
  // is in the caller's list, and an element read back is the same object.
  const pts: Point[] = [{ x: 1, label: "q" }];
  const kept = pts[0];
  replaceFirst(pts);
  console.log(pts[0].x, pts[0].label, kept.label, pts.length);
  const extra: Point = { x: 2, label: "e" };
  pushPoint(pts, extra);
  extra.x = 3;
  console.log(pts.length, pts[1].x, pts[1] === extra, first(pts) === pts[0]);
  const classes: Pt[] = [new Pt(1)];
  const erased: any = classes;
  erased.push(new Pt(2));
  erased[0].x = 10;
  console.log(classes.length, classes[0].x, classes[1].x, same(erased, classes));

  // Nested: a dictionary of record lists, written two levels down.
  const nest: Record<string, Point[]> = { pts: [{ x: 1, label: "m" }] };
  nested(nest);
  console.log(nest.pts[0].x, nest.pts.length, nest.pts[1].label);
  const byName: Record<string, Point> = { a: { x: 1, label: "a" } };
  const view: any = byName;
  view.a.x = 3;
  view.b = { x: 4, label: "b" };
  console.log(byName.a.x, byName.b.x, Object.keys(byName).join(","));

  // `any` variables, fields and `any[]` elements hold the object too.
  const q: Point = { x: 3, label: "q" };
  const qa: any = q;
  qa.x = 11;
  const holder: { v: any } = { v: null };
  holder.v = q;
  holder.v.label = "held";
  const bag: any[] = [];
  bag.push(q);
  bag[0].x = 13;
  const list: number[] = [1];
  bag[1] = list;
  bag[1].push(2);
  console.log(q.x, q.label, qa === q, bag[0] === q, list.length);
}
main();
