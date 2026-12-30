// A dictionary of numbers that has been given a text, and is then read as a record.
interface Point { x: number; y: number; z?: number }
function put(target: any, key: string, value: any): void { target[key] = value; }
function drop(target: any, key: string): void { delete target[key]; }
const raw: any = [{ x: 1, y: 2 }][0];
put(raw, "extra", "before");
const point: Point = raw;
put(raw, "z", 5);
console.log(point.z, raw.z, Object.keys(raw).join());
point.y = 9;
console.log(raw.y, raw.extra, JSON.stringify(raw), JSON.stringify(point));
drop(raw, "z");
console.log(point.z, "z" in raw, Object.keys(point).join());

// One that runs code when it is read stays what it is.
let reads = 0;
const counted: any = { get x() { reads += 1; return reads; }, y: 2 };
const seen: Record<string, number> = counted;
console.log(seen["x"], counted.x, seen["y"]);
