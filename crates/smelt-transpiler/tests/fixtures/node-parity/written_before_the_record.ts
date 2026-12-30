// The object is stored as a dictionary of numbers before a record type names it.
interface Point { x: number; y: number; z?: number }
function put(target: any, key: string, value: any): void { target[key] = value; }
function drop(target: any, key: string): void { delete target[key]; }
const raw: any = [{ x: 1, y: 2 }][0];
put(raw, "extra", "before");
const point: Point = raw;
put(raw, "x", "late");
console.log(point.x, raw.x, JSON.stringify(point), JSON.stringify(raw));
console.log(Object.keys(point).join(), Object.keys(raw).join());
put(raw, "z", 5);
console.log(point.z, Object.keys(raw).join());
put(raw, "x", 7);
console.log(point.x + 1, raw.x);
drop(raw, "z");
console.log(point.z, "z" in raw, Object.keys(point).join());
point.y = 9;
console.log(raw.y, raw.extra);
