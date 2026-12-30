// The property that tells the records of a union apart.
interface Circle { kind: "circle"; r: number }
interface Square { kind: "square"; side: number }
interface Rect { kind: "rect"; w: number; h: number }
type Shape = Circle | Square | Rect;
function area(shape: Shape): number {
  switch (shape.kind) {
    case "circle": return 3 * shape.r * shape.r;
    case "square": return shape.side * shape.side;
    case "rect": return shape.w * shape.h;
  }
}
function name(shape: Shape): string { return "a " + shape.kind; }
function same(a: Shape, b: Shape): boolean { return a.kind === b.kind; }
const shapes: Shape[] = [{ kind: "circle", r: 1 }, { kind: "square", side: 2 }, { kind: "rect", w: 2, h: 3 }];
for (const shape of shapes) console.log(name(shape), area(shape), shape, JSON.stringify(shape), shape.kind);
console.log(same(shapes[0]!, shapes[1]!), same(shapes[2]!, shapes[2]!));
console.log(shapes.filter((s): s is Square => s.kind === "square").map((s) => s.side));
const kinds = new Map<string, number>();
for (const { kind } of shapes) kinds.set(kind, (kinds.get(kind) ?? 0) + 1);
console.log(kinds);
type Action = { type: "add"; n: number } | { type: "sub"; n: number } | { type: "reset" };
function step(state: number, action: Action): number {
  if (action.type === "add") return state + action.n;
  if (action.type === "sub") return state - action.n;
  return 0;
}
console.log(step(step(5, { type: "add", n: 2 }), { type: "sub", n: 1 }), step(3, { type: "reset" }));
