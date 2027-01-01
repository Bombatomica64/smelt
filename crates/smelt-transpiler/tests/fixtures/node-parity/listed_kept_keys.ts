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
interface Odd { n: number; toString?: () => string; constructor?: Function; valueOf?: () => number }
const odd: Odd = { n: 1 }; const own: Odd = { n: 2, toString: () => "own" };
console.log(Object.keys(odd), Object.keys(own), Object.entries(odd).length);
const unseen: unknown = odd; console.log(Object.keys(unseen as Odd), Object.keys(JSON.parse('{"n":3}') as Odd));
