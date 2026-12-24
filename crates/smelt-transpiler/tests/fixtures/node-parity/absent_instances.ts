// `instanceof` on a value that may be absent, in one way or in two: `null` and
// `undefined` are instances of nothing, and a value that is there answers as it
// does alone.

class Shape {
  size: number;
  constructor(size: number) {
    this.size = size;
  }
}
class Square extends Shape {}
class Failure extends Error {}

type Both<T> = T | null | undefined;

// A union of texts and objects, tested both ways round.
function stamp(value: string | Date | null | undefined): string {
  if (value !== null && !(value instanceof Date)) {
    return value === undefined ? "undefined" : value;
  }
  return value === null ? "null" : "date " + value.getTime();
}
function group(value: string | Set<number> | null | undefined): string {
  return value instanceof Set ? "set" : String(value);
}
console.log(stamp("s"), stamp(null), stamp(undefined), stamp(new Date(5)));
console.log(group("s"), group(null), group(undefined), group(new Set([1])));

function shapeOrText(value: string | Shape | null | undefined): string {
  if (value instanceof Square) return "square " + value.size;
  if (value instanceof Shape) return "shape " + value.size;
  return String(value);
}
console.log(shapeOrText(new Square(2)), shapeOrText(new Shape(3)), shapeOrText("t"), shapeOrText(null), shapeOrText(undefined));

// One class, absent in one way and in two.
function isDate(value: Both<Date>): boolean {
  return value instanceof Date;
}
function isShape(value: Both<Shape>): boolean {
  return value instanceof Shape;
}
function isSquare(value: Both<Shape>): boolean {
  return value instanceof Square;
}
function squareIsShape(value: Square | undefined): boolean {
  return value instanceof Shape;
}
function squareIsShapeToo(value: Both<Square>): boolean {
  return value instanceof Shape;
}
function failureIsError(value: Both<Failure>): boolean {
  return value instanceof Error;
}
console.log(isDate(new Date(1)), isDate(null), isDate(undefined));
console.log(isShape(new Square(1)), isShape(null), isShape(undefined));
console.log(isSquare(new Square(1)), isSquare(new Shape(1)), isSquare(null), isSquare(undefined));
console.log(squareIsShape(new Square(1)), squareIsShape(undefined));
console.log(squareIsShapeToo(new Square(1)), squareIsShapeToo(null), squareIsShapeToo(undefined));
console.log(failureIsError(new Failure("f")), failureIsError(null), failureIsError(undefined));

// Collections and buffers.
function isSet(value: Set<number> | undefined): boolean {
  return value instanceof Set;
}
function isMap(value: Both<Map<string, number>>): boolean {
  return value instanceof Map;
}
function isBytes(value: Both<Uint8Array>): boolean {
  return value instanceof Uint8Array;
}
function isBuffer(value: ArrayBuffer | null): boolean {
  return value instanceof ArrayBuffer;
}
console.log(isSet(new Set([1])), isSet(undefined));
console.log(isMap(new Map([["a", 1]])), isMap(null), isMap(undefined));
console.log(isBytes(new Uint8Array(1)), isBytes(null), isBytes(undefined));
console.log(isBuffer(new ArrayBuffer(1)), isBuffer(null));

// A record is an instance of no class.
function recordIsDate(value: Both<{ at: number }>): boolean {
  return value instanceof Date;
}
console.log(recordIsDate({ at: 1 }), recordIsDate(null), recordIsDate(undefined));

// A value read from a list and from a record, where the absence is the reader's.
const shapes: (Shape | null)[] = [new Square(4), null];
const held: { shape?: string | Shape | null } = {};
console.log(shapes[0] instanceof Square, shapes[1] instanceof Shape, held.shape instanceof Shape);
function heldIsShape(from: { shape?: string | Shape | null }): boolean {
  return from.shape instanceof Shape;
}
held.shape = null;
console.log(heldIsShape(held));
held.shape = shapes[0];
console.log(held.shape instanceof Shape, held.shape instanceof Square);
