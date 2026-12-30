export {};
interface Point { x: number; y: number }
interface Item { id: number; name: string; ok?: boolean }

// The type declares two properties, the object has three.
const full = { x: 1, y: 2, label: "t" };
const p: Point = full;
const keys = Object.keys(p) as (keyof Point)[];
for (const key of keys) {
  const value = p[key];
  console.log(key, value, typeof value, value === undefined, `${value}`, value ?? 0, value ? 1 : 2);
}
const copy: Record<string, unknown> = {};
for (const key of keys) copy[key] = p[key];
console.log(copy);
let sum = 0;
for (const key of keys) if (typeof p[key] === "number") sum += p[key];
console.log(sum);

// Properties of several types.
const wide = { id: 1, name: "n", ok: true, tags: ["a", "b"], when: null };
const item: Item = wide;
for (const key of Object.keys(item) as (keyof Item)[]) {
  const value = item[key];
  if (typeof value === "string") console.log(key, value.length);
  else if (typeof value === "boolean") console.log(key, !value);
  else console.log(key, value);
}

// Written at a key read out of the object.
const target: Point = { x: 1, y: 2 };
(target as unknown as Record<string, unknown>)["z"] = "added";
for (const key of Object.keys(target) as (keyof Point)[]) console.log(key, target[key]);
