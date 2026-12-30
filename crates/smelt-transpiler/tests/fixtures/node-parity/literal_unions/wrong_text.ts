// A wrong text reaches one arm of a union through `any`.
interface Circle { kind: "circle"; r: number }
interface Square { kind: "square"; side: number }
type Shape = Circle | Square;
export function area(shape: Shape): number {
  switch (shape.kind) {
    case "circle": return 3 * shape.r;
    case "square": return shape.side;
    default: return -1;
  }
}
const circle: Circle = { kind: "circle", r: 1 };
const square: Square = { kind: "square", side: 2 };
const own: Circle["kind"] = circle.kind;
console.log(own, area(circle), area(square), circle.kind === "circle");
const open: any = circle;
open.kind = "blob";
const after: Circle["kind"] = circle.kind;
console.log(after, circle.kind, area(circle), circle);
open.kind = "square";
console.log(circle.kind, circle);
console.log(square.kind, square);
