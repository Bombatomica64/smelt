interface Point { x: number; y: number }
interface Line { from: Point; name: string }
interface Gap { size: number | undefined; label: string }

function put(target: any, value: any): void { target.x = value; }
function putAt(target: any, key: string, value: any): void { target[key] = value; }

const named: Point = { x: 1, y: 2 };
put(named, "big");
console.log(named.x, `${named.x}`, typeof named.x, JSON.stringify(named), named.y);

const line: Line = { from: { x: 1, y: 2 }, name: "l" };
put((line as any).from, "deep");
console.log(line.from.x, JSON.stringify(line));

const first: Point = { x: 3, y: 4 };
const second = first;
put(first, true);
console.log(second.x, second === first);

const keyed: Point = { x: 5, y: 6 };
putAt(keyed, ["x", "y"][keyed.x - 4]!, "computed");
console.log(keyed.x, keyed.y);

const gap: Gap = { size: undefined, label: "g" };
putAt(gap, "size", "wide");
console.log(gap.size, gap.size === undefined, gap.size ?? "none");
putAt(gap, "size", undefined);
console.log(gap.size, gap.size ?? "none");

const healed: Point = { x: 7, y: 8 };
put(healed, "wrong");
put(healed, 9);
console.log(healed.x + 1, JSON.stringify(healed));
put(healed, "wrong");
healed.x = 10;
console.log(healed.x + 1, JSON.stringify(healed));
