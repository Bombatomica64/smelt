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
console.log(absent(null), absent("a"), present(null), present("a"));
console.log(both(undefined), both(null), both("b"));

export {};
