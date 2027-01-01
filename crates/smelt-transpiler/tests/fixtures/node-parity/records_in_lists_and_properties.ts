// A record that another one holds directly and in a list, a tuple, a dictionary, a Map or
// a Set is one object, whichever of them it is reached by at a wider type argument.
interface Box<V> { value: V }
interface Page<V> { boxes: Box<V>[]; top?: Box<V>; maybe: (Box<V> | undefined)[]; rows: Box<V>[][] }
interface Mixed<V> { pair: [Box<V>, number]; by: Record<string, Box<V>> }
function fill(page: Page<unknown>): void {
  for (const box of page.boxes) box.value = "n";
  page.top = page.boxes[0];
  const first = page.maybe[0];
  if (first) first.value = "m";
  page.rows[0][0].value = "r";
}
function fillMixed(mixed: Mixed<unknown>): void {
  mixed.pair[0].value = "p";
  mixed.by.k.value = "k";
}
const boxes: Box<string>[] = ["a", "b", "c", "d", "e"].map((value) => ({ value }));
const page: Page<string> = { boxes: [boxes[0]], maybe: [boxes[2], undefined], rows: [[boxes[3]]] };
const mixed: Mixed<string> = { pair: [boxes[1], 1], by: { k: boxes[4] } };
fill(page);
fillMixed(mixed);
console.log(boxes[0].value, page.top === boxes[0], page.boxes[0] === boxes[0]);
console.log("tuple", boxes[1].value, mixed.pair[0] === boxes[1]);
console.log("optional", boxes[2].value, page.maybe[0] === boxes[2], page.maybe.length);
console.log("nested", boxes[3].value, page.rows[0][0] === boxes[3]);
console.log("record", boxes[4].value, mixed.by.k === boxes[4]);
interface Chain<V> { value: V | null; next: Chain<V> | null }
function wipe<T>(chain: Chain<T>): void { const w: Chain<unknown> = chain; w.value = null; if (w.next) { w.next.value = undefined; } }
const end: Chain<number> = { value: 2, next: null };
const start: Chain<number> = { value: 1, next: end };
wipe(start);
console.log(start.value, end.value, start.next === end);

interface Shelf<V> { by: Map<string, Box<V>>; all: Set<Box<V>>; pairs: [string, Box<V>][]; dicts: Record<string, Box<V>>[] }
function fillShelf(shelf: Shelf<unknown>): void {
  const box = shelf.by.get("k");
  if (box) box.value = "n";
  for (const one of shelf.all) one.value = "s";
  for (const [, one] of shelf.pairs) one.value = "p";
  for (const one of shelf.dicts) one.d.value = "d";
}
const others: Box<string>[] = ["a", "b", "c", "d"].map((value) => ({ value }));
const shelf: Shelf<string> = { by: new Map([["k", others[0]]]), all: new Set([others[1]]), pairs: [["p", others[2]]], dicts: [{ d: others[3] }] };
fillShelf(shelf);
console.log("map", others[0].value, shelf.by.get("k") === others[0]);
console.log("set", others[1].value, shelf.all.has(others[1]));
console.log("pairs", others[2].value, shelf.pairs[0][1] === others[2]);
console.log("dicts", others[3].value, shelf.dicts[0].d === others[3]);
const byName = new Map([["x", others[0]]]);
const wide: Map<string, Box<unknown>> = byName;
const found = wide.get("x");
if (found) found.value = "w";
console.log("plain", others[0].value, byName.get("x") === others[0], wide.get("x") === others[0], wide.size);
