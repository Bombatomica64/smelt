// An object at an interface with wider type arguments is the same object there.
interface Cell<V> {
  value: V;
  items: V[];
  byName: Map<string, V>;
  spare?: V;
}
const cell: Cell<number> = { value: 1, items: [1], byName: new Map() };
const wide: Cell<unknown> = cell;
wide.value = 7;
wide.items.push(2);
wide.byName.set("one", 1);
wide.spare = 9;
console.log(cell.value, cell.items.join(), cell.byName.get("one"), cell.spare);
cell.items.push(3);
cell.byName.set("two", 2);
console.log(wide.items.length, wide.byName.get("two"), wide.byName.size);
wide.items = [4, 5];
wide.byName = new Map([["three", 3]]);
console.log(cell.items.join(), cell.byName.get("three"), cell.byName.size);

interface Pair<V> {
  value: V;
  items: V[];
}
const pair: Pair<number> = { value: 1, items: [1] };
const open: Pair<unknown> = pair;
open.value = "x";
console.log(`${open.value} ${pair.value} ${JSON.stringify(pair)}`);
open.value = 8;
console.log(`${open.value} ${pair.value} ${JSON.stringify(pair)}`);
