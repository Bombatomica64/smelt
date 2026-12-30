export {};
interface Point { x: number; y: number }
const full = { x: 1, y: 2, label: "t" };
const p: Point = full;
const closed = { a: 1, b: 2 };

function each<T extends object>(object: T, call: (value: T[keyof T], key: keyof T) => void): void {
  for (const key of Object.keys(object) as Array<keyof T>) call(object[key], key);
}
function mapped<T extends object, R>(object: T, call: (value: T[keyof T]) => R): Record<string, R> {
  const out: Record<string, R> = {};
  for (const key of Object.keys(object) as Array<keyof T>) out[key as string] = call(object[key]);
  return out;
}
function picked<T extends object>(object: T, keep: (value: T[keyof T]) => boolean): Partial<T> {
  const out: Partial<T> = {};
  for (const key of Object.keys(object) as Array<keyof T>) {
    const value = object[key];
    if (keep(value)) out[key] = value;
  }
  return out;
}

each(p, (value, key) => console.log(key, value, typeof value));
console.log(mapped(p, (value) => String(value)), mapped(p, () => 1));
console.log(picked(p, (value) => typeof value === "number"));
console.log(picked(p, (value) => typeof value === "string"));
// Every key of this one is declared.
console.log(mapped(closed, (value) => value * 2));
