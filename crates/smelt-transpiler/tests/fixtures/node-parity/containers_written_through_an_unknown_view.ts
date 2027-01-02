class Cell<V> {
  map = new Map<string, V>();
  seen = new Set<V>();
  constructor(public value: V) {}
  put(key: string, value: V): void {
    this.map.set(key, value);
  }
}
interface Box<V> {
  value: V;
}

// The map and the set of an object seen at `unknown` are the object's own.
function fill(cell: Cell<unknown>, item: unknown): number {
  cell.map.set("k", item);
  cell.seen.add(item);
  cell.put("p", item);
  return cell.map.size + cell.seen.size;
}
const cell = new Cell("a");
const map = cell.map;
console.log(fill(cell, "v"), map.get("k"), map.get("p"), cell.seen.has("v"), map === cell.map);

// So is a list of objects, or of records: one added at `unknown` is in it.
function add(cells: Cell<unknown>[], boxes: Box<unknown>[], item: unknown): number {
  cells.push(new Cell(item));
  boxes.push({ value: item });
  cells[0].value = item;
  return cells.length + boxes.length;
}
const cells = [cell];
const box: Box<string> = { value: "b" };
const boxes = [box];
console.log(add(cells, boxes, "q"), cells.length, cells[1].value, cell.value, cells[0] === cell);
console.log(boxes.length, boxes[1].value, boxes[0] === box);
