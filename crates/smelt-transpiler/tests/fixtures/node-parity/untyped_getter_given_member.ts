export {};

interface Named { id: number; name: string; tag?: string }

class Counter { made = 0; get id(): number { this.made += 1; return this.made; } }
const raw: any = new Counter();
raw.name = "n";
const item: Named = raw;
console.log(item.id, item.id, item.name, raw.made);
