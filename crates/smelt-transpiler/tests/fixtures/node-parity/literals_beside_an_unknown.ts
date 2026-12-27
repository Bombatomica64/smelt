// A list of literals stays the list the callee appends to in a program that also holds an `unknown`.
export {};
function put<T>(items: T[], x: T): number { items.push(x); return items.length; }
function add<T>(items: T[], ...more: T[]): T[] { for (const x of more) { items.push(x); } return items; }
function last<T>(items: T[]): T { return items[items.length - 1]; }
function pick<T>(items: T[], x: T, by: (item: T) => number): number { return by(items[0]) + by(x); }
const a = { k: 1 };
const rows = [a];
console.log(put([{ k: 1 }], { k: 2 }), put(rows, a), put([{ k: 1 }], a), put(rows, { k: 5 }), rows);
console.log(put([{ k: 1, name: "a" }], { k: 2, name: "b" }));
const all = add([{ k: 1 }], { k: 2 }, { k: 3 });
all[1].k = 9;
console.log(all, all.length, last([{ k: 4 }, { k: 6 }]).k);
console.log(pick([{ k: 1 }], { k: 2 }, (item) => item.k * 2));
const loose: unknown = JSON.parse("[1]");
console.log(loose);
