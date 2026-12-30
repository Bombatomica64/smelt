export {};

interface Item { id: number; tag?: string; next?: Item }

class Counter { made = 0; get id(): number { this.made += 1; return this.made; } }
const raw: any = new Counter();
const item: Item = raw;
console.log(item.id, item.id, raw.made);
