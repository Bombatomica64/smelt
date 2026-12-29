// A container or an instance found in a union with an arm of `T` is the caller's own: a write through it is seen there.
export {};

class Box<T> {
  value: T;
  constructor(value: T) {
    this.value = value;
  }
}
interface Point {
  n: number;
}

function setIn<T>(v: Map<string, T> | T | null, x: T): number {
  if (v instanceof Map) {
    v.set("k", x);
    return v.size;
  }
  return v === null ? -1 : 0;
}
function moveIn<T>(v: Map<string, T> | T, x: T): void {
  if (v instanceof Map) {
    v.delete("a");
    v.set("b", x);
  }
}
function addTo<T>(v: Set<T> | T, x: T): number {
  if (!(v instanceof Set)) return 0;
  v.add(x);
  return v.size;
}
function pushTo<T>(v: T[] | T | null, x: T): number {
  if (Array.isArray(v)) {
    v.push(x);
    return v.length;
  }
  return 0;
}
function fill<T>(v: Box<T> | T | undefined, x: T): boolean {
  if (v instanceof Box) {
    v.value = x;
    return true;
  }
  return false;
}

const numbers = new Map<string, number>([["a", 1]]);
console.log("map", setIn<number>(numbers, 2), numbers.size, numbers.get("k"), setIn<number>(null, 2), setIn<number>(5, 2));
moveIn<number>(numbers, 3);
console.log("delete", numbers.size, numbers.has("a"), numbers.get("b"));
const words = new Set<string>();
console.log("set", addTo<string>(words, "w"), words.size, [...words].join(), addTo<string>("w", "x"));
const list: boolean[] = [];
console.log("list", pushTo<boolean>(list, true), list.join(), pushTo<boolean>(null, true), pushTo<boolean>(false, true));
const box = new Box<string>("before");
console.log("instance", fill<string>(box, "after"), box.value, fill<string>(undefined, "after"), fill<string>("s", "after"));

// Handed on to a function that writes.
function put<T>(target: Map<string, T>, x: T): void {
  target.set("h", x);
}
function include<T>(target: Set<T>, x: T): void {
  target.add(x);
}
function append<T>(target: T[], x: T): void {
  target.push(x);
}
function handOn<T>(m: Map<string, T> | T, s: Set<T> | T, l: T[] | T, x: T): void {
  if (m instanceof Map) put(m, x);
  if (s instanceof Set) include(s, x);
  if (Array.isArray(l)) append(l, x);
}
const m1 = new Map<string, Point>();
const s1 = new Set<Point>();
const l1: Point[] = [];
const point: Point = { n: 1 };
handOn<Point>(m1, s1, l1, point);
point.n = 5;
console.log("handed on", m1.get("h")?.n, m1.size, s1.has(point), l1[0].n, l1.length);

// Held in a field, and in a class with a bound.
class Holder<T extends object> {
  held: Map<string, T> | T;
  constructor(held: Map<string, T> | T) {
    this.held = held;
  }
  write(x: T): void {
    const held = this.held;
    if (held instanceof Map) held.set("f", x);
  }
}
const m2 = new Map<string, Point>();
new Holder<Point>(m2).write(point);
console.log("field", m2.size, m2.get("f") === point);

// With two absent values, and after two tests in a row.
function refill<T>(x: T, v?: Set<T> | T | null): string {
  if (v instanceof Set) {
    v.clear();
    v.add(x);
    return "refilled";
  }
  if (v === null) return "null";
  return v === undefined ? "undefined" : "value";
}
const digits = new Set<number>([1, 2]);
console.log("absent", refill<number>(7, digits), digits.size, refill<number>(7, null), refill<number>(7), refill<number>(7, 3));
function pushOr<T>(x: T, v?: T[] | null): number {
  if (v === null || v === undefined) return -1;
  v.push(x);
  return v.length;
}
const letters = ["a"];
console.log("both", pushOr<string>("b", letters), letters.join(), pushOr<string>("b", null), pushOr<string>("b"));

// `T` itself may be the container the test asks for.
function first<T>(v: Map<string, T> | T, x: T): T | undefined {
  if (v instanceof Map) {
    v.set("k", x);
    return v.get("k");
  }
  return v;
}
const outer = new Map<string, Map<string, number>>();
const inner = new Map<string, number>();
console.log("nested", first<Map<string, number>>(outer, inner) === inner, outer.size, inner.size);
function kind<T>(v: Date | T): string {
  return v instanceof Date ? "date" : "other";
}
console.log("kind", kind<number>(3), kind<Date>(new Date(0)), kind<number>(new Date(0)));

// `T` keys a map the function makes.
function keyed<T>(v: Map<string, T>, s: Set<T> | T, x: T): number {
  const seen = new Map<T, number>();
  seen.set(x, 1);
  seen.set(x, 2);
  v.set("k", x);
  if (s instanceof Set) s.add(x);
  return seen.size;
}
const m3 = new Map<string, number>();
const s3 = new Set<number>();
console.log("keyed", keyed<number>(m3, s3, 3), m3.get("k"), s3.has(3));
