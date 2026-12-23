// An object that enters an arm of another union is still that object: a write
// through the slot is seen by the caller, and `===` holds.
interface Circle { kind: "circle"; size: number; color: string }
interface Square { kind: "square"; size: number; color: string }
interface Round { kind: "circle"; size: number }
interface Block { kind: "square"; size: number }

const grow = (shape: Block | Round): void => {
  shape.size = 7;
  if (shape.kind === "square") shape.size = 9;
};
const same = (left: Block | Round, right: Block | Round): boolean => left === right;
let kept: Block | Round | undefined;
const keep = (shape: Block | Round): void => {
  kept = shape;
};

const run = (shape: Circle | Square): void => {
  grow(shape);
  keep(shape);
  console.log(shape.size);
  shape.size = 0.5;
  console.log(shape.size, kept?.size, same(shape, shape), JSON.stringify(shape), Object.keys(shape).join());
};
run({ kind: "circle", size: 1, color: "red" });
run({ kind: "square", size: 1, color: "blue" });

const lone: Square = { kind: "square", size: 2, color: "green" };
grow(lone);
console.log(lone.size, same(lone, lone));

// Beside an arm both unions have.
const raise = (shape: Block | Round | string): void => {
  if (typeof shape !== "string") shape.size = 11;
};
const pass = (shape: Circle | Square | string): void => raise(shape);
const red: Circle = { kind: "circle", size: 1, color: "red" };
pass(red);
pass("none");
console.log(red.size, JSON.stringify(red));
