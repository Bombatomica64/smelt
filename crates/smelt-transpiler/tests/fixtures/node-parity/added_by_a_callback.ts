export {};
interface Point { x: number; y: number }
function mapValues<T extends object, V>(object: T, call: (value: T[keyof T], key: keyof T) => V): V[] {
  const out: V[] = [];
  for (const key of Object.keys(object) as (keyof T)[]) out.push(call(object[key], key));
  return out;
}
const show = (p: Point): string => mapValues(p, (value, key) => `${String(key)}=${String(value)}`).join(" ");

function each(values: unknown[], call: (value: any) => void): void { for (const value of values) call(value); }
const p: Point = { x: 1, y: 2 };
each([p], (value) => { value.label = "t"; });
console.log(show(p));
