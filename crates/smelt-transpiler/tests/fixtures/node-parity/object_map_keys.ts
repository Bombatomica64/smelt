// Objects as the keys of a `Map`: each is one key, whatever it holds.
const first = { x: 1 };
const second = { x: 1 };
const seen = new Map<{ x: number }, string>();
seen.set(first, "first");
seen.set(second, "second");
console.log(seen.size, seen.get(first), seen.get(second));
first.x = 5;
console.log(seen.has(first), seen.delete(first), seen.has(first), seen.get({ x: 1 }));
interface Point { x: number }
const point: Point = { x: 1 };
seen.set(point, "point");
console.log(seen.get(point), seen.size, [...seen.keys()].map((key) => key.x).join());
for (const key of seen.keys()) key.x += 1;
console.log(second.x, point.x);
