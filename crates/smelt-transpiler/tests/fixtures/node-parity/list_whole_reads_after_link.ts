// Operations that read a whole list right after erased code wrote to it.
function put(xs: unknown[], value: unknown): void {
  xs.push(value);
}
interface Box {
  items: number[];
}

const box: Box = { items: [1] };
put(box.items, 2);
console.log(structuredClone(box).items.join());
put(box.items, 3);
console.log(JSON.stringify(box));

const rows: number[][] = [[1], [2]];
put(rows[0], 5);
console.log(rows.flat().join());
put(rows[1], 6);
console.log(String(rows), [...rows[1]].length);
