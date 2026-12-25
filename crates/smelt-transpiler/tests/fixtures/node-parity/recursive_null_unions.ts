// An interface among the arms of its own list type, with `null`.
interface Tree { name: string; items: (Tree | null | number)[] }
interface Early { later: (Later | string | undefined)[] }
interface Later { size: number }
const root: Tree = { name: "root", items: [null, 2] };
root.items[0] = { name: "leaf", items: [] };
root.items.push(null, root);
const [first, , missing, itself] = root.items;
console.log(root.items.length, missing === null, itself === root);
if (first !== null && typeof first === "object") console.log(first.name, first.items.length);
console.log(root.items.map((item) => (item === null ? "null" : typeof item === "number" ? item + 1 : item.name)).join());
const early: Early = { later: [{ size: 1 }, "text", undefined] };
for (const item of early.later) console.log(item === undefined ? "none" : typeof item === "string" ? item.length : item.size);
console.log(JSON.stringify(early));
