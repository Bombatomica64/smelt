/** A type parameter answers `typeof` as its constraint does, in a program where a class
 *  can be seen through the interface (`Pet` has static properties) and where the
 *  constraint names several kinds. */
class Pet { static label = "pet"; }
interface Labelled { label: string }
interface Tagged { tag: string }

function bounded<T extends Labelled>(m: T | (() => string) | string | undefined): string {
  if (typeof m === "function") return "function";
  if (m && typeof m === "object") return "object " + m.label;
  return "other " + m;
}
function either<T extends Labelled | Tagged>(m: T | string): string {
  if (typeof m === "function") return "function";
  if (typeof m === "object") return "label" in m ? "labelled" : "tagged";
  return "text " + m;
}
function alone<T extends Labelled>(m: T): string {
  if (typeof m === "function") return "function";
  return "object " + m.label;
}
function cases<T extends Labelled>(m: T | number): string {
  switch (typeof m) {
    case "function": return "function";
    case "object": return "object " + m.label;
    default: return "number " + m;
  }
}
function several<T extends string | number>(x: T | boolean): string {
  if (typeof x === "string") return "text " + x;
  if (typeof x === "number") return "number " + x;
  return typeof x + " " + x;
}
function excluded<T extends string | number>(x: T | null): string {
  if (typeof x !== "string") return "not text but " + typeof x;
  return x + "!";
}

/** A constraint with an absence answers its kind too. */
function orNull<T extends string | null>(x: T | number): string {
  if (typeof x !== "object") return typeof x === "number" ? "number " + x : "text " + x;
  return "null";
}
function orUndefined<T extends string | undefined>(x: T | number): string {
  if (typeof x === "undefined") return "undefined";
  if (typeof x === "number") return "number " + x;
  return "text " + x;
}
function aloneOrUndefined<T extends string | undefined>(x: T): string {
  return typeof x === "undefined" ? "undefined" : "text " + x;
}
function twoOrUndefined<T extends string | undefined, U extends number | undefined>(x: T | U): string {
  if (typeof x === "undefined") return "undefined";
  return typeof x === "number" ? "number " + x : "text " + x;
}
function recordOrNull<T extends { v: number } | null>(x: T | string): string {
  if (typeof x === "string") return "text " + x;
  return x === null ? "null" : "object " + x.v;
}
function labelledOrNull<T extends Labelled | null>(x: T | number): string {
  if (typeof x === "function") return "function";
  if (typeof x === "object") return x === null ? "null" : "object " + x.label;
  return "number " + x;
}
function switched<T extends string | null>(x: T | number): string {
  switch (typeof x) {
    case "object": return "null";
    case "string": return "text " + x;
    default: return "number " + x;
  }
}

/** `null` answers `"object"`, so excluding `"undefined"` leaves it. */
function absent(x: string | null): string {
  if (typeof x !== "undefined") return x === null ? "null" : "text " + x;
  return "undefined";
}
function present(x: string | null): string {
  return typeof x !== "object" ? x.toUpperCase() : "null";
}
function both(x: string | null | undefined): string {
  if (typeof x === "undefined") return "undefined";
  return x === null ? "null" : x;
}

const plain = { label: "plain" };
console.log(bounded(plain), bounded(Pet), bounded("s"), bounded(undefined), bounded(() => "f"));
console.log(either(plain), either({ tag: "t" }), either(Pet), either("x"));
console.log(alone(plain), alone(Pet), cases(plain), cases(Pet), cases(2));
console.log(several("a"), several(1), several(true));
console.log(excluded("a"), excluded(1), excluded(null));
console.log(orNull("s"), orNull(null), orNull(1), switched("s"), switched(null), switched(1));
console.log(orUndefined("s"), orUndefined(undefined), orUndefined(1));
console.log(aloneOrUndefined("s"), aloneOrUndefined(undefined), twoOrUndefined("s"), twoOrUndefined(2), twoOrUndefined(undefined));
console.log(recordOrNull("s"), recordOrNull(null), recordOrNull({ v: 3 }));
console.log(labelledOrNull(plain), labelledOrNull(null), labelledOrNull(Pet), labelledOrNull(4));
console.log(absent(null), absent("a"), present(null), present("a"));
console.log(both(undefined), both(null), both("b"));

export {};

/** The same with no constraint: the arm of `T` holds the string and the number. */
function anyOf<T>(x: T | boolean): string {
  if (typeof x === "string") return "text " + x;
  if (typeof x === "number") return "number " + (x + 1);
  return typeof x + " " + x;
}
console.log(anyOf("a"), anyOf(1), anyOf(true));
