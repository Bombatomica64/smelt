export {};
const src: Record<string, unknown> = { b: "text", n: 5, gone: undefined };
function values<T>(): T[] { return Object.values(src) as T[]; }
values<string>().forEach((one) => { console.log(one, typeof one); });
console.log(values<string>().map((one) => [one]), values<number>().filter((one) => one === 5));
for (const one of values<string>()) console.log(one, typeof one);
const all = values<string>(); console.log(all, all[2], typeof all[1], all[0]!.length);
function entry<T>(k: string): { key: string; value: T } { return { key: k, value: src[k] as T }; }
const found = entry<string>("missing"); console.log(found, found.value, typeof found.value);
const { value } = entry<number>("b"); console.log(value, typeof value);
