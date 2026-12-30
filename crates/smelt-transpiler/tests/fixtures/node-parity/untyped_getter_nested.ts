export {};

interface Item { id: number; tag?: string; next?: Item }

let runs = 1;
const loop: any = { get id() { return runs; } };
loop.next = loop;
const list: Item[] = [loop, { id: 1 }];
runs = 40;
console.log(list[0].next?.next?.id, list[0].next === list[0], list.map((item) => item.id).join());
