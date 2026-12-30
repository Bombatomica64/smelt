export {};
interface Point { x: number; y: number }
function mapValues<T extends object, V>(object: T, call: (value: T[keyof T], key: keyof T) => V): V[] {
  const out: V[] = [];
  for (const key of Object.keys(object) as (keyof T)[]) out.push(call(object[key], key));
  return out;
}
const show = (p: Point): string => mapValues(p, (value, key) => `${String(key)}=${String(value)}`).join(" ");

// Only the caller of the function that has the object knows that it is written.
function run(change: (value: any) => void): string {
  const p: Point = { x: 1, y: 2 };
  change(p);
  return show(p);
}
console.log(run((value) => { value.label = "t"; }), run(() => {}));
