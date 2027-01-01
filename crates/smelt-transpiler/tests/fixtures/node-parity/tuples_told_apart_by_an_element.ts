// A test of one element of a tuple says which tuple of a union it is.
type Message = ["count", number] | ["text", string] | ["list", number[]];
function read(message: Message): number { if (message[0] === "count") return message[1] + 1; if (message[0] === "text") return message[1].length; message[1].push(9); return message[1][0]; }
const given = [1, 2];
console.log(read(["count", 2]), read(["text", "abc"]), read(["list", given]), given);
interface Wide { 0: string | number; 1: number[] | string }
interface Narrow extends Wide { 0: string; 1: number[] }
function first(of: Narrow): string { of[1].push(1); return of[0] + "!"; }
const list: number[] = [];
const narrow: Narrow = { 0: "n", 1: list };
console.log(first(narrow), list, (narrow as Wide)[0]);
class Box<T> { 0: T | undefined; 1: T[] = []; put(value: T) { this[0] = value; this[1].push(value); return this[0]; } last(): T | undefined { return this[0]; } }
const box = new Box<string | number>(); console.log(box.put(3), box[0], box[1], box.put("s"), box[0]);
const loose: [string | number, { [key: string]: string | number }] = ["a", { k: 1 }];
const same = loose[1]; loose[0] = 4; console.log(loose[0] + 1, loose[1] === same, loose[1]["k"]);
let some: [string | null, number?] = [null]; console.log(some[0], some[1]); some = ["x", 1]; if (some[0] !== null) console.log(some[0].length, some[1]);
const row = { 0: "a", 1: 2 } as { 0: string; 1: number }; const mixed = Object.assign(row, { 0: 5 as unknown as string }); console.log(mixed[1], mixed["1"]);
function swap(pair: readonly [string, number] | readonly [number, string]) { const [a, b] = pair; return typeof pair[0] === "string" ? pair[0].toUpperCase() + b : a + String(pair[1]); }
console.log(swap(["q", 1]), swap([2, "w"]));
