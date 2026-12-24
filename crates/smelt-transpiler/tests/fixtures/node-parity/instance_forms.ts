// A value answers `instanceof` alike alone, beside `null`, beside both absences and in a union.
type Both<T> = T | null | undefined;

// Classes held as a type of their own.
function promise(alone: Promise<number>, maybe: Both<Promise<number>>, either: Promise<number> | string): string {
  return [alone instanceof Promise, maybe instanceof Promise, either instanceof Promise, maybe instanceof Map].join();
}
function regexp(alone: RegExp, orNull: RegExp | null, maybe: Both<RegExp>, either: RegExp | string): string {
  return [alone instanceof RegExp, orNull instanceof RegExp, maybe instanceof RegExp, either instanceof RegExp].join();
}
console.log(promise(Promise.resolve(1), Promise.resolve(1), Promise.resolve(1)), promise(Promise.resolve(1), null, "s"));
console.log(regexp(/a/, /a/, /a/, /a/), regexp(/a/, null, undefined, "s"));

// `Map` and `WeakMap` share a type, and the value says which it is.
interface Key {
  k: number;
}
function weak(maybe: Both<WeakMap<Key, number>>, either: WeakMap<Key, number> | string): string {
  return [maybe instanceof WeakMap, maybe instanceof Map, either instanceof WeakMap, either instanceof Map].join();
}
function strong(maybe: Both<Map<string, number>>, either: Set<number> | string): string {
  return [maybe instanceof Map, maybe instanceof WeakMap, either instanceof Set, either instanceof WeakSet].join();
}
console.log(weak(new WeakMap(), new WeakMap()), weak(null, "s"), strong(new Map(), new Set([1])), strong(undefined, "s"));

// Host classes.
function bytes(maybe: Both<Uint8Array>, either: Uint8Array | string, buffer: ArrayBuffer | null): string {
  return [maybe instanceof Uint8Array, maybe instanceof Int8Array, either instanceof Uint8Array, buffer instanceof ArrayBuffer].join();
}
function address(orNull: URL | null, either: URLSearchParams | string, date: Both<Date>): string {
  return [orNull instanceof URL, orNull instanceof Date, either instanceof URLSearchParams, date instanceof Date].join();
}
console.log(bytes(new Uint8Array(2), new Uint8Array(2), new ArrayBuffer(2)), bytes(null, "s", null));
console.log(address(new URL("http://a.b/"), new URLSearchParams("a=1"), new Date(0)), address(null, "s", undefined));

// A slot may hold an instance of a class below its own type.
class Failure extends Error {}
class Registry extends Map<string, number> {}
class Shape {
  side = 1;
}
class Square extends Shape {
  edge = 2;
}
function kind(alone: Error, maybe: Both<Error>): string {
  return [alone instanceof TypeError, alone instanceof RangeError, maybe instanceof Failure, maybe instanceof Error].join();
}
function file(alone: Blob, orNull: Blob | null, either: Blob | string): string {
  return [alone instanceof File, orNull instanceof File, either instanceof File, either instanceof Blob].join();
}
function square(orNull: Square | null, either: Shape | string): string {
  return [orNull instanceof Shape, either instanceof Square, either instanceof Shape].join();
}
function registry(alone: Registry, either: Registry | string): string {
  return [alone instanceof Map, alone instanceof Set, either instanceof Map].join();
}
console.log(kind(new TypeError("t"), new Failure("f")), kind(new Error("e"), null), kind(new Failure("f"), new Error("e")));
console.log(file(new File(["x"], "n"), new File(["x"], "n"), new File(["x"], "n")), file(new Blob(["x"]), null, new Blob(["x"])));
console.log(square(new Square(), new Square()), square(null, new Shape()), registry(new Registry(), new Registry()), registry(new Registry(), "s"));

// One arm is a type parameter: the value says which class it is.
function isDate<T>(value: T | string): boolean {
  return value instanceof Date;
}
console.log(isDate(new Date(0)), isDate("s"), isDate(1));

// A type that settles the answer still leaves the operand to be evaluated.
let calls = 0;
function next<T>(value: T): T {
  calls += 1;
  return value;
}
console.log(next([1]) instanceof Array, calls, next(new Date(0)) instanceof Date, calls, next(Promise.resolve(1)) instanceof Promise, calls);
console.log(Array.isArray(next([1])), calls, Array.isArray(next("a")), calls, next(/a/) instanceof RegExp, calls);
