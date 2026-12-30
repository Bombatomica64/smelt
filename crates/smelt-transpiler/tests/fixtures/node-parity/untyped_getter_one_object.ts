export {};

interface Item { id: number; tag?: string; next?: Item }

const raw: any = { get id() { return 1; } };
const first: Item = raw;
const second: Item = raw;
first.tag = "t";
console.log(first === second, first === raw, second.tag, raw.tag, Object.keys(raw).join());
