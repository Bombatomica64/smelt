// `x ?? d` where `T` is a container, a record or a union: only a value that can
// be absent is asked, and the value handed back is the one that was read.
interface Point { x: number; y: number }
function firstOr<T>(xs: T[], d: T): T { return xs[0] ?? d; }
function either<T>(a: T, b: T): T { return a ?? b; }
function absent<T>(xs: T[]): string { return `${xs[0] === undefined} ${xs[0] === null}`; }
const large: number[] = [];
for (let i = 0; i < 100000; i++) { large.push(i); }
let sum = 0;
for (let i = 0; i < 2000; i++) { sum += firstOr([large], []).length; }
console.log(sum, firstOr([large], []) === large, either(large, []) === large);
const names = new Map<string, number>([["a", 1]]);
const point: Point = { x: 1, y: 2 };
console.log(either(names, new Map()) === names, either(point, { x: 0, y: 0 }) === point, firstOr<Point>([], point) === point);
// Unions: with a null arm, with an undefined arm, with a list, without any.
console.log(firstOr<string | number | null>([null], "d"), firstOr<string | number | null>(["s"], "d"), firstOr<string | number | null>([], 3));
console.log(either<string | number | undefined>(undefined, 4), either<string | number | undefined>(0, 4), either<string | number>("", "d"));
const mixed: (number[] | string | null)[] = [null];
console.log(firstOr(mixed, "none"), firstOr<number[] | string | null>([large], null) === large, either<number[] | string | null>(null, null));
console.log(absent<string | number | null>([null]), absent<string | number | null>([]), absent<string | number | undefined>([undefined]), absent([large]));
class Slot<T> { constructor(value: T) { this.value = value; } value: T; or(d: T): T { return this.value ?? d; } }
console.log(new Slot<string | number | null>(null).or("slot"), new Slot<string | number | null>(1).or("slot"), new Slot(large).or([]) === large);
// A union with an arm of a type parameter that can be absent.
function mixedOr<T>(xs: (T | number)[], d: T | number): T | number { return firstOr<T | number>(xs, d); }
function known<T>(x: T | number): T | number { return either<T | number>(x, 9); }
console.log(mixedOr<string | null>([null], 1), mixedOr<string | null>(["s"], 1), mixedOr<string | undefined>([undefined], 2), mixedOr<string>([5], 1));
console.log(known<string | null>(null), known<string | null>("k"), known<boolean | undefined>(undefined), known<boolean>(false));
interface Held<T> { v: T | number }
function openHeld<T>(held: Held<T>, d: T | number): T | number { return firstOr<T | number>([held.v], d); }
const held: Held<string | null>[] = [{ v: null }, { v: "h" }, { v: 0 }];
console.log(openHeld(held[0]!, 6), openHeld(held[1]!, 6), openHeld(held[2]!, 6));
