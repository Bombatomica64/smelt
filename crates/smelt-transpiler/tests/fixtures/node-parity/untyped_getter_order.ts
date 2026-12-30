export {};

interface Item { id: number; tag?: string; next?: Item }

let runs = 0;
const raw: any = { id: 1, get tag() { runs++; return runs > 1 ? "late" : undefined; } };
const item: Item = raw;
console.log(runs, item.tag, item.tag, runs);
