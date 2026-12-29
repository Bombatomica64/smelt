export {};

interface Item { id: number; tag?: string; next?: Item }

const raw: any = {
  size: 2,
  get id(): number { return this.size * 10; },
  set id(size: number) { this.size = size; },
};
const item: Item = raw;
raw.size = 3;
console.log(item.id);
item.id = 4;
console.log(raw.size, item.id, JSON.stringify(item));
const fixed: any = { get id() { return 1; } };
const refusing: Item = fixed;
try { refusing.id = 2; } catch (e) { console.log(e instanceof TypeError, refusing.id); }
