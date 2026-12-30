export {};
interface Point { x: number; y: number }
function mapValues<T extends object, V>(object: T, call: (value: T[keyof T], key: keyof T) => V): V[] {
  const out: V[] = [];
  for (const key of Object.keys(object) as (keyof T)[]) out.push(call(object[key], key));
  return out;
}
const show = (p: Point): string => mapValues(p, (value, key) => `${String(key)}=${String(value)}`).join(" ");

function deep(value: any): void { const inner = value.at; inner.label = "t"; }
const p: Point = { x: 1, y: 2 };
deep({ at: p });
console.log(show(p));
