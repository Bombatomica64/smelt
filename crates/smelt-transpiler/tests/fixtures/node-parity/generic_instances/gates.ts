// Type parameters that only a union, an erased rest or a returned closure spells.
interface Parcel { id: number; weight: number }
function pick<T>(cb: (value: T | string) => boolean): boolean { return cb("a"); }
function spread<T>(cb: (...args: unknown[]) => T): T { return cb(1, "b"); }
function firstOf<T>(...parts: Array<T | T[]>): T | undefined {
  for (const part of parts) { if (Array.isArray(part)) { if (part.length > 0) return part[0]; } else return part; }
  return undefined;
}
function onlyCallback<T>(test: ((item: T) => boolean) | string, item: T): boolean { return typeof test === "string" ? test === "all" : test(item); }
function dispatch<T>(callback: (...values: unknown[]) => unknown): (data: T[]) => unknown { return (data) => callback(data); }
function wide<T>(value: any): T { return value; }
function rows<T>(value: any): T[] { return value; }
const p: Parcel = { id: 1, weight: 2 };
console.log(pick<number>((v) => v === "a"), spread((...a) => a.length) + 1);
const found = firstOf<Parcel>([], [p]);
if (found) found.weight = 9;
console.log(p.weight, firstOf(3, 4), firstOf<string>("x"), firstOf<Parcel>()?.id);
console.log(onlyCallback((i: Parcel) => i.id === 1, p), onlyCallback("all", 3));
const shared: unknown[] = [1];
const back = dispatch((...v) => { (v[0] as unknown[]).push(2); return v[0]; })(shared) as unknown[];
back.push(3);
console.log(back === shared, shared.length);
const list = [p];
const same = rows<Parcel>(list);
same.push({ id: 2, weight: 3 });
console.log(list.length, wide<Parcel>(p) === p, wide<number>(4) + 1);
const unknownItems = JSON.parse("[5,6]");
console.log(firstOf(unknownItems), firstOf(unknownItems, 7));
