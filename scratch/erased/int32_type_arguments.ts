// `int32` as a type argument: a Map keyed by it, and a class around it.
import type { int32 } from "bun";
interface Row { row: int32 }
class Box<T> {
  constructor(public v: T, public rest?: T) {}
  set(v: T): void { this.v = v; }
}
const r: Row = { row: 5 };

const names = new Map<int32, string>([[3, "three"], [30, "thirty"], [r.row, "five"]]);
function look(n: number, i: int32): string {
  return `${names.get(n)} ${names.has(n)} ${names.get(i)} ${names.has(i)} ${names.get(n + i)}`;
}
console.log(names.get(3), names.has(3), names.get(4), names.has(3.5), names.get(-0));
console.log(look(3, 30)); console.log(look(3.5, 5)); console.log(look(NaN, 4));
console.log(look(4294967299, 3)); console.log(look(2 ** 40, 30)); console.log(look(-1, 6));
let asked = 0;
function next(): number { asked += 1; return asked * 1.5; }
console.log(names.has(next()), names.get(next()), asked);
function drop(n: number): boolean { return names.delete(n); }
console.log(drop(3.5), names.size, drop(3), names.size, names.delete(30.5), names.delete(30), names.size);
["a", "b"].forEach((_, index) => console.log(names.has(index), names.get(index + 5)));

const counts = new Map<int32, int32>([[1, 2]]);
counts.set(r.row, r.row);
counts.set(7, 8);
let total = 0;
for (const key of [1, 5, 7]) total += key * counts.get(key)!;
console.log(counts, counts.get(r.row), total);
const wide = new Map<number, string>([[r.row, "w"]]);
console.log(wide.get(r.row), wide.has(r.row), wide.get(5), wide.delete(r.row), wide.size);

const box = new Box<int32>(4);
box.set(6);
const other = new Box<int32>(r.row, 9);
const maybe = new Box<int32 | undefined>(3);
const boxes: Box<int32>[] = [box, new Box(11), other];
console.log(box, other.v + 1, other.rest, maybe.v, boxes.map((b) => b.v));
