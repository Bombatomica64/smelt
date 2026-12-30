export {};

interface Item { id: number; tag?: string; next?: Item }

let runs = 1;
const raw: any = { get id() { return runs; } };
const item: Item = raw;
const copy = { ...item };
const { id } = item;
runs = 2;
console.log(copy.id, id, item.id);
