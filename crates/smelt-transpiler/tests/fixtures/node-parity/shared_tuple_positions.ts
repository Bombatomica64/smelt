// A shared tuple of arrays that look alike, filled from values of unknown type.
type Lists = [number[], string[]];
function parse(text: string): Lists { return JSON.parse(text) as Lists; }
const empty = parse("[[], []]");
const other = empty;
empty[1].push("x");
empty[0].push(1);
other[1].push("y");
console.log(JSON.stringify(empty), other === empty, empty[1].join("-"), empty[0][0] + 1);
other[0] = [9];
console.log(empty[0].length, empty[0][0] + 1);

type Sized = [number[], [number, number]];
const sized = JSON.parse("[[1, 2], [3, 4]]") as Sized;
const named = sized;
sized[0].push(5);
named[1] = [6, 7];
console.log(sized[0].join(), sized[1][0] + sized[1][1], JSON.stringify(named));
const [front, ...rest] = sized;
front.push(8);
console.log(sized[0].length, rest.length, rest[0][1]);

type Turned = [string[], number[]];
const turned = JSON.parse("[[], [1]]") as Turned;
const again = turned;
again[1] = [2, 3];
turned[0].push("t");
console.log(JSON.stringify(turned), turned[1][1] - 1);

// The same list type, not a tuple: the elements say what they are.
const plain = JSON.parse('[["a"], [1], []]') as (number[] | string[])[];
for (const item of plain) console.log(item.length, typeof item[0]);

interface Point { x: number; y: number }
interface Named { x: number; y: number; name: string }
type Both = [Point, Named];
const both = JSON.parse('[{ "x": 1, "y": 2, "name": "extra" }, { "x": 3, "y": 4, "name": "n" }]') as Both;
const same = both;
same[0].x += 1;
same[1] = { x: 7, y: 8, name: "new" };
console.log(both[0].x + both[0].y, both[1].name, both[1].x, same === both);
const [point, ...points] = both;
console.log(point.y, points[0].name, point === both[0]);

type Whole = [readonly number[], number[]];
function whole(given: readonly number[]): Whole {
  const out: unknown[] = [given, [given.length]];
  return out as Whole;
}
const data = [1, 2, 3] as const;
const kept = whole(data);
const held = kept;
held[1] = [4, 5, 6];
console.log(kept[0] === data, kept[0][2], kept[1].join(), held === kept);
const [one, ...others] = kept;
console.log(one === data, others[0] === kept[1]);

type Tables = [Record<string, number>, Record<string, string>];
const tables = JSON.parse('[{}, {}]') as Tables;
const sameTables = tables;
tables[0]["a"] = 1;
sameTables[1]["b"] = "two";
sameTables[1] = { ...sameTables[1], c: "three" };
console.log(JSON.stringify(tables), tables[0]["a"] + 1, tables[1]["b"] + 1);
const unknownLists: unknown = [[], ["s"]];
const cast = unknownLists as Lists;
const castAgain = cast;
castAgain[0].push(3);
castAgain[1] = ["r"];
console.log(cast[0][0] + 1, cast[1][0] + 1, JSON.stringify(cast));
function add(numbers: number[]): void { numbers.push(50); }
add(cast[0]);
const numbers = cast[0];
numbers.push(51);
console.log(cast[0].join());
const wide: (number[] | string[])[] = cast;
console.log(wide.length, JSON.stringify(wide));
const maps: [Map<string, number>, Set<string>, number[], string[]] = [new Map(), new Set(), [1], ["a"]];
const sameMaps = maps;
sameMaps[2] = [2];
sameMaps[0].set("k", 5);
sameMaps[1].add("m");
console.log((maps[0].get("k") ?? 0) + maps[2][0], maps[1].has("m"), maps[3][0] + 1);

// The same value under names of literal and of plain types.
type Rows<T extends readonly unknown[]> = [T] | [T, ...T[][]] | T[][];
function chunk<T extends readonly number[]>(given: T, size: number): [T, number[]] {
  const out: unknown[] = [];
  for (let at = 0; at < given.length; at += size) out.push(given.slice(at, at + size));
  out.push(given.length === 0 ? [] : [given.length]);
  return out as [T, number[]];
}
const literal = [1, 2, 3] as const;
const chunks = chunk(literal, 10);
console.log(JSON.stringify(chunks[0]), chunks[0].length, chunks[0][0] + chunks[0][2]);
console.log("copy is the same:", (chunks[0] as unknown) === literal, Object.is(chunks[0], literal));

function wrapped<T extends readonly number[]>(given: T): [T, number[]] {
  const out: unknown[] = [given, [given.length]];
  return out as [T, number[]];
}
const taken = wrapped(literal);
console.log("same is the same:", taken[0] === literal, Object.is(taken[0], literal), taken[0][1]);
const [leading, ...following] = taken;
console.log("destructured:", leading === literal, leading[2], following.length, following[0][0]);

type Mixed = [[number, number], string[]];
const mixed: Mixed = [[1, 2], ["a"]];
const sameMixed = mixed;
sameMixed[1].push("b");
console.log(mixed[0][0] + 1, mixed[1].join());
const lists: [number[], [number, number]] = [[1], [2, 3]];
const inner = lists[0];
lists[0].push(1);
inner.push(5);
console.log(lists[0].length, inner === lists[0], lists[1][0] + lists[1][1]);
const erased: unknown = [[7], [8, 9]];
const read = erased as [number[], [number, number]];
const sameRead = read;
sameRead[0].push(70);
console.log(read[0].length, read[0][1], read[1][0] + read[1][1]);
const [head, ...tail] = read;
console.log(head.length, tail.length, tail[0][1]);
