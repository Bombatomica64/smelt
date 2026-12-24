// A constant that holds a built-in iterator, iterated in one place.
function walk(items: number[]): number {
  const values = items.values();
  let total = 0;
  for (const value of values) total += value;
  return total;
}
console.log(walk([1, 2, 3]), walk([]));

// What happens to the array between the declaration and the loop shows.
function changedMeanwhile(): string {
  let items = ["a", "b"];
  const entries = items.entries();
  items.push("c");
  items[0] = "z";
  items = ["other"];
  const seen: string[] = [];
  for (const [at, item] of entries) {
    seen.push(`${at}${item}`);
    if (seen.length < 2) items.push("more");
  }
  return `${seen.join()} ${items.length}`;
}
console.log(changedMeanwhile());

// A loop around the use goes on with one iterator; one around both makes a new one.
function around(items: number[]): string {
  const once = items.values();
  const parts: string[] = [];
  for (let turn = 0; turn < 3; turn++) {
    const again = items.keys();
    let line = "";
    for (const value of once) {
      line += value;
      if (value === 2) break;
    }
    for (const at of again) line += `_${at}`;
    parts.push(line);
  }
  return parts.join(" ");
}
console.log(around([1, 2, 3]));

// So does a function that is called twice.
function shared(items: number[]): string {
  const kept = items.values();
  const rest = (): string => [...kept].join();
  return `${rest()}|${rest()}`;
}
console.log(shared([4, 5]));

// The name of the constant can stand for another one inside.
function shadowed(first: number[], second: number[]): string {
  const it = first.values();
  let line = "";
  {
    const it = second.keys();
    for (const at of it) line += at;
  }
  return line + first.length;
}
console.log(shadowed([7, 8, 9], [0, 0]));

// Spreads, maps, sets and matches.
const map = new Map<string, number>([["a", 1], ["b", 2], ["c", 3]]);
const keys = map.keys();
map.delete("a");
map.set("d", 4);
console.log([...keys].join());
const pairs = map.entries();
for (const [key, value] of pairs) {
  if (key === "b") map.delete("c");
  console.log(key, value);
}
const members = new Set([3, 1, 2]).values();
console.log(Math.max(...members));
const matches = "a1b22".matchAll(/\d+/g);
for (const match of matches) console.log(match[0], match.index);
export const exported = [5, 6].values();
for (const value of exported) if (value === 5) break;
console.log(exported.next().value);

// Destructuring an array's values reads the array.
const row = [1, 2, 3];
const [x, , z, missing] = row.values();
console.log(x, z, missing);
const [head, ...tail] = row.values();
tail.push(head);
console.log(tail.join(), row.join());
[row[1], row[0]] = row.values();
console.log(row.join());
const [firstKey] = row.keys();
console.log(firstKey);
let left = 0;
let right = 0;
const stepped = [4, 5, 6].values();
[left, right] = stepped;
console.log(left, right, stepped.next().value);
[left] = new Map([["k", 8]]).values();
console.log(left);
