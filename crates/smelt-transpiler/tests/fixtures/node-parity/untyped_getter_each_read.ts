export {};

interface Item { id: number; tag?: string; next?: Item }

let count = 0;
const raw: any = { get id() { count++; return 7; }, tag: "g" };
const item: Item = raw;
console.log(count);
console.log(item.id + item.id, count);
let level = 1;
const live: any = { get id() { return level; } };
const other: Item = live;
level = 5;
const read = (one: Item): number => one.id;
console.log(other.id, read(other), JSON.stringify(other));
