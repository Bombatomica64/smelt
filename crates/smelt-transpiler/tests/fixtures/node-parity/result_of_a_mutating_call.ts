// What a generic function returns after it also changes an array argument.
//
// Each function picks a `T` or `null`, so one body serves every call and its
// result comes back untyped; the caller reads it at its own type.
export {};

class Shape {
  constructor(public sides: number) {}
}

function keepSome<T>(value: T, seen: T[]): T | null {
  seen.push(value);
  return seen.length > 1 ? value : null;
}
function keep<T>(value: T, seen: T[]): T {
  seen.push(value);
  const picked = seen.length > 1 ? value : null;
  return picked === null ? value : picked;
}
function keepPair<T>(value: T, seen: T[]): [T, number] {
  seen.push(value);
  const picked = seen.length > 1 ? value : null;
  return [value, picked === null ? 0 : seen.length];
}
function keepNamed<T>(value: T, seen: T[]): Record<string, T> {
  seen.push(value);
  const picked = seen.length > 1 ? value : null;
  return { [picked === null ? "first" : "later"]: value };
}
function keepAll<T>(value: T, seen: T[]): T[] {
  seen.push(value);
  const picked = seen.length > 1 ? value : null;
  if (picked !== null) {
    seen.push(value);
  }
  return seen;
}
function count<T>(value: T, seen: T[]): number {
  seen.push(value);
  const picked = seen.length > 1 ? value : null;
  return picked === null ? 0 : seen.length;
}

const shapes: Shape[] = [];
const square = new Shape(4);
console.log(keepSome(square, shapes) === null);
const some = keepSome(square, shapes);
if (some !== null) {
  some.sides = 5;
}
console.log(square.sides, some === square);
keep(square, shapes).sides = 6;
console.log(square.sides);
const pair = keepPair(square, shapes);
pair[0].sides = 7;
console.log(square.sides, pair[1]);
keepNamed(square, shapes)["later"].sides = 8;
console.log(square.sides);
const again = keepAll(square, shapes);
again.push(new Shape(3));
console.log(shapes.length, again === shapes, shapes.at(-1)?.sides);
console.log(count(square, shapes));

const numbers: number[] = [1];
console.log(keep(2, numbers) + 1, keepSome(3, numbers), keepPair(4, numbers), keepNamed(5, numbers));
console.log(keepAll(6, numbers).length, count(7, numbers), numbers);

const texts: string[] = [];
console.log(keepSome("z", texts) === null);
console.log(keepSome("b", texts)?.toUpperCase(), keep("a", texts).toUpperCase());
console.log(keepPair("c", texts), keepNamed("d", texts), texts);
