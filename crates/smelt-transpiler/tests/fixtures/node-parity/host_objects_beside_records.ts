type Dot = { [x: string]: string | File | Dot };
const put = (form: Dot, key: string, value: string | File): void => {
  let nested: Dot = form;
  const keys = key.split(".");
  keys.forEach((k, i) => {
    if (i === keys.length - 1) { nested[k] = value; return; }
    if (!nested[k] || typeof nested[k] !== "object" || Array.isArray(nested[k]) || nested[k] instanceof File) nested[k] = {};
    nested = nested[k] as unknown as Dot;
  });
};
const form: Dot = {};
put(form, "a.b.c", "1"); put(form, "a.b.d", "2"); put(form, "e", new File(["xy"], "n.txt"));
console.log(form.a, JSON.stringify(form.a));
for (const [k, v] of Object.entries(form)) console.log(k, typeof v === "string" ? v : v instanceof File ? v.name + v.size : Object.keys(v).join());
type Flat = { [x: string]: string | File | { [x: string]: string } };
const flat: Flat = {};
const open = (key: string): void => { flat[key] = {}; };
open("a");
const inner = flat.a as { [x: string]: string }; inner.b = "1";
console.log(flat, inner);
const read = (text: string): string | File | { [x: string]: string } => JSON.parse(text);
const u = read('{"z":"1"}'); console.log(u instanceof File, u);
const whens = (value: unknown): Date | { [key: string]: number } => value as Date | { [key: string]: number };
for (const value of [new Date(0), { a: 1 }]) { const w = whens(value); console.log(w instanceof Date ? w.getTime() : Object.keys(w).join()); }
