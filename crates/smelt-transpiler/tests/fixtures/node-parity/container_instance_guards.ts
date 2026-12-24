// `o instanceof Map`, `Set` and `Array` leave one arm of a union on each side, and
// a write in either branch reaches the caller's object.
interface Box<T> { v: T }
const box: Box<number> = { v: 1 };

function store(o: Box<number> | Map<string, string>, t: number, u: string): string {
  if (o instanceof Map) {
    o.set("k", u);
    return "map" + o.size;
  }
  o.v = t;
  return "box";
}
console.log(store(box, 3, "u"), box.v);
const map = new Map<string, string>();
console.log(store(map, 3, "u"), map.get("k"));

function add(o: Set<string> | string[] | Box<number>, item: string): number {
  if (o instanceof Set) {
    o.add(item);
    return o.size;
  }
  if (o instanceof Array) {
    o.push(item);
    return o.length;
  }
  o.v += 1;
  return o.v;
}
const set = new Set(["a"]);
const list = ["a", "b"];
console.log(add(set, "c"), [...set].join(), add(list, "c"), list.join(), add(box, "c"), box.v);

function either<T, U>(o: Box<T> | Map<string, U>, t: T, u: U): string {
  if (o instanceof Map) {
    o.set("g", u);
    return "map" + o.size;
  }
  o.v = t;
  return "box";
}
console.log(either(box, 8, "u"), box.v, either(map, 3, "w"), map.get("g"));

function size(o: Map<string, string> | undefined | string): number {
  if (!(o instanceof Map)) {
    return o === undefined ? -1 : o.length;
  }
  return o.size;
}
console.log(size(map), size("abc"), size(undefined));

function kind(o: string[] | string | null | undefined): string {
  if (Array.isArray(o)) {
    return "list" + o.length;
  }
  return o === null ? "null" : o === undefined ? "undefined" : "text" + o.length;
}
console.log(kind(["a"]), kind("ab"), kind(null), kind(undefined));

function last(o: Map<string, string> | string | null): string {
  if (o instanceof Map) {
    return "map" + o.size;
  }
  return o === null ? "null" : o.toUpperCase();
}
console.log(last(map), last("ab"), last(null));

// `readonly` arrays stay possible on the failed side for TypeScript.
function joined(o: string | readonly string[]): string {
  if (Array.isArray(o)) {
    return o.join("+");
  }
  return typeof o === "object" ? "list" : o;
}
console.log(joined("a"), joined(["b", "c"]));

// `tsc` keeps the containers no write reaches on the failed side, as it does `readonly` arrays.
interface Held { v: number }
function maps(o: ReadonlyMap<string, number> | Held): string {
  if (o instanceof Map) { return "map" + o.size; }
  return "size" in o ? "ro" + o.size : "box" + o.v;
}
console.log(maps(new Map([["a", 1]])), maps({ v: 3 }));
function sets(o: ReadonlySet<number> | Held): string {
  if (!(o instanceof Set)) { return "has" in o ? "ro" + o.size : "box" + o.v; }
  return "set" + o.size;
}
console.log(sets(new Set([1])), sets({ v: 4 }));
function weak(o: WeakMap<Held, number> | Held): string {
  if (o instanceof Map) { return "map"; }
  return "has" in o ? "weak" : "box" + o.v;
}
console.log(weak(new WeakMap()), weak({ v: 5 }));

// A parameter named after a container is not the host's.
class Other { v = 6; }
function shadowed(o: Map<string, number> | Held, Map: typeof Other): string {
  if (o instanceof Map) { return "other"; }
  return "v" in o ? "held" + o.v : "map";
}
console.log(shadowed(new Map([["a", 1]]), Other), shadowed({ v: 7 }, Other));

// A test before it rules out the absent values.
type Rule = string[] | { key: string } | string | null | undefined;
function rule(c: Rule): string {
  if (c !== null && typeof c === "object") { return Array.isArray(c) ? "list" + c.length : "key " + c.key; }
  return String(c);
}
console.log(rule(["a"]), rule({ key: "k" }), rule("s"), rule(null), rule(undefined));

// `T` stays on the failed side of an array test, and `typeof` still tells what it holds.
function picked<T>(items: readonly T[], choice: T | [number] | string): string {
  if (typeof choice === "string") { return "name " + choice; }
  const rest = choice;
  if (Array.isArray(rest)) { return "index " + String(items[rest[0]]); }
  return "item " + typeof rest;
}
console.log(picked([5, 6], "n"), picked([5, 6], [1]), picked<number>([5, 6], 7), picked<boolean>([true], false));
