// A record written at a key that is a text owns what it was given there.
interface Row { id: number; label: string }
class Box { width = 1; height = 2; }
interface Shape { width: number; height: number }
interface Plain { a: number; b: number }
type Place = { x: number } | { y: number };
const text: string = JSON.parse('"extra"');
function put(row: Row, key: string, value: number): void { row[key as keyof Row] = value as never; }
const row: Row = { id: 1, label: "one" };
put(row, text, 7); put(row, "id", 5);
console.log(Object.keys(row), Object.values(row), Object.entries(row), JSON.stringify(row));
const box = new Box();
box[text as keyof Box] = 3;
console.log(Object.keys(box), Object.values(box), Object.entries(box), JSON.stringify(box));
const shape: Shape = box;
console.log(Object.keys(shape), Object.values(shape));
const place: Place = { x: 1 };
place[text as keyof Place] = 4 as never;
console.log(Object.keys(place), JSON.stringify(place));
function set(plain: Plain, key: keyof Plain, value: number): void { plain[key] = value; }
const plain: Plain = { a: 1, b: 2 };
set(plain, "a", 8); for (const key of ["a", "b"] as const) set(plain, key, plain[key] + 1);
console.log(Object.keys(plain), Object.values(plain), Object.entries(plain), JSON.stringify(plain));
// Names every object inherits are no properties of its own.
interface Odd { n: number; toString?: () => string; constructor?: Function }
const odd: Odd = { n: 1 }; const own: Odd = { n: 2, toString: () => "own" };
console.log(Object.keys(odd), Object.keys(own), Object.entries(odd).length);
const unseen: unknown = odd; console.log(Object.keys(unseen as Odd), Object.keys(JSON.parse('{"n":3}') as Odd));
// Nor are methods, accessors and what a class has: an object owns only its fields.
class Base { first = 1; inherited(): number { return this.first; } get half(): number { return this.first / 2; } }
class Derived extends Base {
  static count = 9; second = 2; #hidden = 5;
  get total(): number { return this.first + this.second + this.#hidden; }
  set total(value: number) { this.second = value; }
  method(): number { return this.total; }
}
interface Seen { first: number; second: number; readonly total: number; readonly half: number }
const derived = new Derived();
console.log(Object.keys(derived), Object.values(derived), Object.entries(derived), JSON.stringify(derived));
const seen: Seen = derived;
console.log(Object.keys(seen), Object.values(seen), Object.entries(seen), JSON.stringify(seen), seen.total);
derived[text as "second"] = 6;
console.log(Object.keys(derived), Object.keys(seen), JSON.stringify(seen));
// A key that was `any`, or is read where it is used, may be any text too.
interface Inline { a: number; b: number }
const names: string[] = JSON.parse('["extra","b"]');
const inline: Inline = { a: 1, b: 2 };
inline[names[0] as any as keyof Inline] = 3;
console.log(Object.keys(inline), JSON.stringify(inline), inline[names[0] as any as keyof Inline], inline[names[1] as keyof Inline]);
interface Loose { a: number; b: number }
const loose: Loose = { a: 1, b: 2 }; const anyKey: any = names[0];
function putLoose(target: Loose, key: any): void { target[key as keyof Loose] = 4; }
putLoose(loose, anyKey);
console.log(Object.keys(loose), loose[anyKey as keyof Loose]);
type Sides = "width" | "height";
function size(target: Shape, side: Sides, value: number): void { target[side] = value; }
interface Claimed extends Shape { depth?: number }
const claimed: Claimed = { width: 1, height: 2 };
size(claimed, names[0] as Sides, 9); size(claimed, "width", 5);
console.log(Object.keys(claimed), JSON.stringify(claimed));
