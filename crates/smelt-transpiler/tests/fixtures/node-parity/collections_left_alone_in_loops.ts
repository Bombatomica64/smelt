// Loops over a Map or Set that nothing changes while they run, over storage that earlier deletes
// left holes in, and loops where the change comes from somewhere else.
function filled(size: number): Map<string, number> {
  const map = new Map<string, number>();
  for (let i = 0; i < size; i++) map.set(`k${i}`, i);
  return map;
}
function shown(map: Map<string, number>): string {
  let text = "";
  for (const [key, value] of map) text += `${key}=${value} `;
  for (const key of map.keys()) text += key.length;
  let sum = 0;
  for (const value of map.values()) sum += value;
  map.forEach((value, key) => { sum += value * key.length; });
  return `${text}| ${sum}`;
}

for (const size of [0, 1, 5, 12, 13, 30]) {
  const map = filled(size);
  console.log(size, shown(map));
  map.delete("k0");
  console.log("first deleted", shown(map));
  map.delete("k3");
  map.delete(`k${size - 1}`);
  map.set("k0", 100);
  console.log("more deleted, one added", shown(map));
  for (let i = 0; i < size; i += 2) map.delete(`k${i}`);
  console.log("half deleted", shown(map));
  map.clear();
  console.log("cleared", shown(map));
  map.set("last", 1);
  console.log("one again", shown(map));
}

const queue = new Set<number>();
for (let i = 0; i < 100; i++) {
  queue.add(i);
  if (i >= 7) queue.delete(i - 7);
}
let line = "";
for (const n of queue) line += `${n} `;
for (const [a, b] of queue.entries()) line += a + b;
console.log("queue", line);

// Leaving a loop at the delete.
function removeFirstOver(map: Map<string, number>, limit: number): string {
  for (const [key, value] of map) {
    if (value > limit) {
      map.delete(key);
      return key;
    }
  }
  return "none";
}
const few = filled(6);
console.log(removeFirstOver(few, 2), removeFirstOver(few, 2), removeFirstOver(few, 9), shown(few));

// The change is made by another name, a function, a method, a callback or a getter.
function drop(map: Map<string, number>, key: string): void {
  map.delete(key);
}
function visit(map: Map<string, number>, other: Map<string, number>, each: (key: string) => void): string {
  let seen = "";
  for (const [key] of map) {
    seen += `${key} `;
    other.delete(key);
  }
  for (const [key] of map) {
    seen += `${key} `;
    each(key);
  }
  return seen;
}
const one = filled(5);
console.log(visit(one, one, () => {}), one.size);
const two = filled(5);
console.log(visit(two, filled(0), (key) => drop(two, key)), two.size);
const three = filled(4);
console.log(visit(three, filled(3), (key) => { if (three.size < 7) three.set(`${key}+`, 0); }), three.size);

class Shelf {
  items = filled(5);
  get dropped(): number {
    this.items.delete("k1");
    return this.items.size;
  }
  take(key: string): void {
    this.items.delete(key);
  }
}
const shelf = new Shelf();
let taken = "";
for (const [key] of shelf.items) taken += `${key}:${shelf.dropped} `;
for (const [key] of shelf.items) {
  taken += `${key} `;
  shelf.take(key);
}
console.log(taken, shelf.items.size);

// Nested: the inner loop reads, the outer one deletes.
const outer = filled(5);
let pairs = 0;
for (const [key] of outer) {
  for (const [, value] of outer) pairs += value;
  outer.delete(key);
}
console.log("nested", pairs, outer.size);

// Code the loop does not name: a consumer between two steps of a generator, an
// object's own `toJSON` and `toString`, a name typed `any`.
function* keysOf(map: Map<string, number>): Generator<string> {
  for (const [key] of map) yield key;
}
const consumed = filled(6);
let steps = "";
for (const key of keysOf(consumed)) {
  steps += `${key} `;
  consumed.delete("k0");
  consumed.delete("k1");
  consumed.delete("k4");
}
console.log("yield", steps, consumed.size);

class Note {
  map: Map<string, number>;
  key: string;
  constructor(map: Map<string, number>, key: string) {
    this.map = map;
    this.key = key;
  }
  toJSON(): string {
    this.map.delete(this.key);
    return "json";
  }
  toString(): string {
    this.map.delete(this.key);
    return "text";
  }
}
function printed(map: Map<string, number>, note: Note): string {
  let seen = "";
  for (const [key] of map) seen += key + JSON.stringify(note);
  return seen;
}
function templated(map: Map<string, number>, note: Note): string {
  let seen = "";
  for (const [key] of map) seen += `${key}${note} `;
  return seen;
}
const json = filled(4);
console.log(printed(json, new Note(json, "k0")), json.size);
const text = filled(4);
console.log(templated(text, new Note(text, "k0")), text.size);

function untyped(map: Map<string, number>): string {
  const other: any = map;
  let seen = "";
  for (const [key] of map) {
    seen += `${key} `;
    other.delete("k0");
    other.delete("k3");
  }
  return seen;
}
const loose = filled(5);
console.log("any", untyped(loose), loose.size);

// And code that runs while the loop waits.
const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
async function slowly(map: Map<string, number>): Promise<string> {
  let seen = "";
  for (const [key, value] of map) {
    seen += `${key}${value} `;
    await pause(40);
  }
  return seen;
}
async function main(): Promise<void> {
  const shared = filled(6);
  const walk = slowly(shared);
  await pause(60);
  shared.delete("k0");
  shared.delete("k1");
  shared.delete("k3");
  shared.set("new", 9);
  console.log("await", await walk, shared.size);
}
main();
