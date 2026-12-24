const colors = { red: "#f00", green: "#0f0" };
type Color = keyof typeof colors;
function hex(c: Color): string { return colors[c]; }
console.log(hex("red"), hex("green"));
const list: { id: number }[] = [{ id: 1 }, { id: 2 }];
console.log(list.map(({ id }) => id * 2), list.find((x) => x.id === 2));
const m = new Map<string, { x: number; y: number }>([["o", { x: 0, y: 0 }]]);
m.get("o")!.x = 5;
console.log(m, m.get("o"));
function swap<T>(p: { a: T; b: T }): { a: T; b: T } { return { a: p.b, b: p.a }; }
console.log(swap({ a: 1, b: 2 }), swap({ a: "x", b: "y" }));
const nested: { p: { q: string } } = { p: { q: "deep" } };
const { p: { q } } = nested;
console.log(q, nested);
const parsed = JSON.parse('{"a":1,"b":2}') as { a: number; b: number };
console.log(parsed.a + parsed.b, parsed);
interface Point { x: number; y: string }
const points = new Map<string, Point>([["o", { x: 0, y: "" }]]);
points.get("o")!.x = 5;
console.log(points.get("o"));
class Bag { length = 4; }
function lengthOf(value: { length: number }): number { return value.length; }
const bag = new Bag();
console.log(lengthOf(bag));
function grow(value: { length: number }): void { value.length = 9; }
grow(bag);
console.log(bag.length);
interface Named { length: number; name: string }
const named: Named = { length: 2, name: "n" };
grow(named);
console.log(named.length, lengthOf(named));
function both(value: { a: number; b: number }): number { return value.a + value.b; }
const sides = { a: 1, b: 2 };
console.log(both(sides), Object.keys(sides).join());
interface Sized { length: number }
const held = new Bag();
let kept: Sized = held;
held.length = 7;
console.log(kept.length, kept);
