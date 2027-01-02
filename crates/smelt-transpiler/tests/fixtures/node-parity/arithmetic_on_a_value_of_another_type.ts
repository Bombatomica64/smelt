// A number by its declared type, which the object holds as a text: an operator converts
// what is there, and `+` joins it. Of a property, an entry of a dictionary and one of a
// `Map`, each written or seen by a wider name.
interface Box { v: number; w: number }
const box: Box = { v: 1, w: 10 };
const map = new Map<string, number>([["v", 1], ["w", 10]]);
function putBox(wide: { v: number | string }, v: string): void { wide.v = v; }
function putMap(wide: Map<string, unknown>, v: string): void { wide.set("v", v); }

function ofProperty(): void {
  console.log("order", box.v > 1, box.v < box.w, box.v <= box.v);
  console.log("numbers", box.v * 2, box.w - box.v, box.v % 4, -box.v, +box.v);
  console.log("bits", box.v | 0, box.v << 1, ~box.v);
  console.log(`sum ${box.v + 1} ${box.w + box.v + 1} ${(box.v + 1) * 2}`);
  if (box.v + 1 > 50) console.log("over");
}

function ofMap(): void {
  console.log("order", map.get("v")! > 1, map.get("v")! < map.get("w")!);
  console.log("numbers", map.get("v")! * 2, map.get("w")! - map.get("v")!, -map.get("v")!, +map.get("v")!, +map.get("none")!);
  console.log("bits", map.get("v")! | 0, ~map.get("v")!);
  console.log(`sum ${map.get("v")! + 1} ${map.get("w")! + map.get("v")! + 1}`);
}

function ofDictionary(seen: Record<string, number>): void {
  console.log("order", seen.v > 1, seen.v < seen.w, seen["v"] > seen.t);
  console.log("numbers", seen.v * 2, seen.w - seen.v, -seen.v, +seen.v);
  console.log("bits", seen.v | 0, ~seen.v);
  console.log(`sum ${seen.v + 1} ${seen.w + seen.v + 1} ${(seen.v + 1) * 2}`);
  console.log("equal", seen.v == 5, seen.v === 5, seen.none + 1);
  try {
    console.log(`in a try ${seen.v + 1}`);
  } catch {
    console.log("threw");
  }
}

interface Mixed { v: string; w: number; t: string }
for (const text of ["5", "x"]) {
  putBox(box, text);
  ofProperty();
  putMap(map, text);
  ofMap();
  const mixed: Mixed = { v: text, w: 10, t: "10" };
  const narrow: { w: number } = mixed;
  ofDictionary(narrow as Record<string, number>);
}
box.v = 2;
map.set("v", 2);
ofProperty();
ofMap();
ofDictionary({ v: 2, w: 10, t: 3 });

// Each sum goes back where only a number fits.
function count(keys: string[], counts: Map<string, number>, totals: Record<string, number>): void {
  for (const key of keys) {
    counts.set(key, (counts.get(key) ?? 0) + 1);
    totals[key] = (totals[key] ?? 0) + 1;
  }
}
const counts = new Map<string, number>([["a", 4]]);
const totals: Record<string, number> = {};
count(["a", "b", "a"], counts, totals);
console.log(counts, totals);
