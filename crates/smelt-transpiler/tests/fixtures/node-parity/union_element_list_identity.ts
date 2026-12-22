// Lists whose element is a union the source spells.
function put<T>(xs: T[], v: T): T[] {
  if (xs.length > 50) throw new Error("full");
  xs.push(v);
  return xs;
}
function fill(xs: unknown[], value: unknown): void {
  xs[0] = value;
  xs.push(value);
}
interface Circle { kind: "circle"; radius: number }
interface Square { kind: "square"; side: number }
type Shape = Circle | Square;

const n: (number | string)[] = [1];
const w = put(n, "s");
w.push(1);
console.log(n.length, w === n, n[1]);
fill(n, "z");
n.push(5);
console.log(n.join(), n.length, typeof n[0]);

const circle: Shape = { kind: "circle", radius: 1 };
const shapes: Shape[] = [circle];
const square: Shape = { kind: "square", side: 2 };
fill(shapes, square);
console.log(shapes.length, shapes.map((s) => (s.kind === "circle" ? s.radius : s.side)).join());
put(shapes, circle).push(square);
console.log(shapes.length, shapes[2].kind, shapes[3].kind);

const lists: (number | string[])[] = [1, ["a"]];
const all = lists as unknown[];
(all[1] as unknown[]).push("b");
all.push(["c"]);
const second = lists[1];
console.log(lists.length, typeof second === "number" ? second : second.join());

const maybe: (number | string | undefined)[] = [undefined, 1];
fill(maybe, "m");
fill(maybe, undefined);
console.log(maybe.length, maybe[0], maybe[2], maybe[3]);
