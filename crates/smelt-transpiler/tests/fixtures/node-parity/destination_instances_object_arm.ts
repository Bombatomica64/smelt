// An object that is exactly one arm of the union its destination asks for: the
// call builds the wider box, and the box holds the object itself.
class Box<T> {
  value: T;
  constructor(value: T) { this.value = value; }
}
class Pair { left = 1; right = "r"; }
type Point = { x: number; y: number };
function boxed<T>(value: T): Box<T> { return new Box(value); }
function noted<T>(value: T): Box<T> { console.log(typeof value); return new Box(value); }
function maybe<T>(value: T | null, other: T): Box<T> { return new Box(value === null ? other : value); }

function lists(xs: number[]): void {
  const box: Box<number[] | string> = boxed(xs);
  xs.push(2);
  const held = box.value;
  if (typeof held !== "string") { held.push(3); console.log("list", held, held === xs); }
  console.log(xs, box.value === xs);
  box.value = "s";
  console.log(box.value, xs);
}
function points(p: Point): void {
  const box: Box<Point | string> = boxed(p);
  p.x = 5;
  const held = box.value;
  if (typeof held !== "string") { held.y = 6; console.log("record", held.x, held.y, held === p); }
  console.log(p.x, p.y, box.value === p);
}
function dictionaries(d: Record<string, number>): void {
  const box: Box<Record<string, number> | number> = boxed(d);
  d["b"] = 2;
  const held = box.value;
  if (typeof held !== "number") { held["c"] = 3; console.log("dict", held, held === d); }
  console.log(d);
}
function instances(pair: Pair): void {
  const box: Box<Pair | number> = noted(pair);
  pair.left = 7;
  const held = box.value;
  if (held instanceof Pair) { held.right = "w"; console.log("class", held.left, held === pair); }
  console.log(pair.right, box.value === pair);
}
function maps(m: Map<string, number>): void {
  const box: Box<Map<string, number> | string> = noted(m);
  m.set("b", 2);
  const held = box.value;
  if (typeof held !== "string") { held.set("c", 3); console.log("map", held.size, held === m); }
  console.log([...m.keys()], box.value === m);
}
function absent(xs: number[] | null): Box<number[] | string | null> { return noted(xs); }
function fallback(xs: number[] | null, ys: number[]): Box<number[] | string> { return maybe(xs, ys); }
function both(xs: number[] | Pair): Box<number[] | Pair | string> { return boxed(xs); }

lists([1]);
points({ x: 1, y: 2 });
dictionaries({ a: 1 });
instances(new Pair());
maps(new Map([["a", 1]]));
const list = [4];
console.log(absent(null).value === null, absent(list).value === list);
console.log(fallback(null, list).value === list, fallback(list, [0]).value === list);
console.log(both(list).value === list);
