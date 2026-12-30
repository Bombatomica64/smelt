export {};
type Item<T> = T extends any[] ? T[number] : T;
function first<T>(v: T): Item<T> { return (Array.isArray(v) ? v[0] : v) as Item<T>; }
const n = first([1, 2]);
console.log(n + 1, n.toFixed(1), typeof n);
const s = first("q");
console.log(s.length, s.toUpperCase(), `${s}!`);
const b = first([true]);
console.log(b ? "yes" : "no", !b);
// A cast that is not true is printed as it is, and throws where the number is used.
function lie<T>(v: T): Item<T> { return "text" as unknown as Item<T>; }
const wrong = lie([1]);
console.log(wrong, typeof wrong, JSON.stringify(wrong));
const wide: number | string = wrong;
console.log(wide);
class Box<T> { constructor(private v: T) {}
  item(): Item<T> { return (Array.isArray(this.v) ? this.v[0] : this.v) as Item<T>; } }
const boxed = new Box([4, 5]).item();
console.log(boxed * 2, new Box("w").item().length);
function sum(a: number, b: number): number { return a + b; }
console.log(sum(first([3]), first(4)));
