// The positions `keys()` and `entries()` give are ordinary numbers once they leave the loop:
// keys of a map or set, elements to look for, operands.
const xs = ["a", "b", "c"];
const byIndex = new Map(xs.entries());
console.log(byIndex.get(1), byIndex.has(2), byIndex.size);
const keys = new Set(xs.keys());
console.log(keys.has(1), keys.has(5));
console.log([...xs.keys()].includes(1), [...xs.keys()].indexOf(2));
const list = [...xs.entries()];
console.log(list[1][0] + 0.5, list.map(([i, x]) => i * 2 + x).join());
const at: number[] = [...xs.keys()];
at.push(1.5);
console.log(at.join());
const from = Array.from(xs.keys());
console.log(from.includes(2), from.map((i) => i / 2).join());

function walked(items: string[]): string {
  let text = "";
  for (const i of items.keys()) text += items[i] + i;
  for (const [i, item] of items.entries()) text += item + (i + 1);
  return text;
}
console.log(walked(xs));
