// A callback that answers a pair, where only the checker can tell it from an array.

function swapped<K, V>(map: Map<K, V>): Map<V, K> {
  return new Map([...map].map(([key, value]) => [value, key]));
}

const cells = [{ id: 1, text: "a" }, { id: 2, text: "b" }];
const byId = new Map<number, { id: number; text: string }>(cells.map((cell) => [cell.id, cell]));
byId.get(1)!.text = "z";
console.log(cells[0].text, byId.size);

const constant = cells.map((cell) => [cell.text, cell.id] as const);
console.log(constant[0][0], constant[1][1]);

const pairs: [string, number][] = [["a", 1], ["b", 2]];
console.log(new Map(pairs.map(([key, value]) => [value, key])).get(1), swapped(new Map(pairs)).get(2));
console.log(JSON.stringify(Object.fromEntries(pairs.map(([key, value]) => [`${key}!`, value * 2]))));
