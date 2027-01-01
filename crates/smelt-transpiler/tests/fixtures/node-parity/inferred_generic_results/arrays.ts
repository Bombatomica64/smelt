// Type parameters with a constraint.
function split<T extends readonly unknown[]>(items: T) {
  return { items, size: items.length };
}
const list = [1, 2];
const s = split(list);
console.log(s, s.items === list, split(["a", 1] as const).size);
function keyed<T extends { id: number }>(row: T) {
  return { row, id: row.id };
}
const row = { id: 1, name: "n" };
const k = keyed(row);
k.row.name = "m";
console.log(k, row.name, k.row === row);
function field<T, K extends keyof T>(object: T, key: K) {
  return { key, value: object[key] };
}
console.log(field({ x: 1, y: "s" }, "y"), field({ x: 1 }, "x").value + 1);
function spread<T extends object>(object: T, extra: number) {
  return { ...object, extra };
}
console.log(spread({ q: 1 }, 2), JSON.stringify(spread({ extra: 1, z: 2 }, 3)));
function partial<T>(object: T) {
  return { object: { ...object }, parts: {} as Partial<T> };
}
console.log(partial({ q: 1 }));
const later = <T>(load: () => T) => {
  let value: T | undefined;
  return { get: () => (value ??= load()), ready: () => value !== undefined };
};
const l = later(() => [1]);
console.log(l.ready(), l.get(), l.ready(), l.get() === l.get());
export {};
