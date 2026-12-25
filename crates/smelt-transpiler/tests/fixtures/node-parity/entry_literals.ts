// Object literals inside the entries a Map or a Set is made from.
export {};
interface Item {
  name: string;
  n?: number;
}
const m = new Map<string, Item>([
  ["a", { name: "x" }],
  ["b", { name: "y", n: 2 }],
]);
console.log(m.size, m.get("a")?.name, m.get("b")?.n);
const s = new Set<Item>([{ name: "q" }]);
for (const i of s) console.log(i.name);
