type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

function clone(value: Json): Json {
  if (Array.isArray(value)) return value.map(clone);
  if (value !== null && typeof value === "object") {
    const out: { [key: string]: Json } = {};
    for (const key of Object.keys(value)) out[key] = clone(value[key]);
    return out;
  }
  return value;
}
function equal(a: Json, b: Json): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((item, at) => equal(item, b[at]));
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") return false;
  if (Array.isArray(a) || Array.isArray(b)) return false;
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((key) => key in b && equal(a[key], b[key]));
}
function sum(value: Json): number {
  switch (typeof value) {
    case "number": return value;
    case "string": return value.length;
    case "boolean": return value ? 1 : 0;
    default: break;
  }
  if (value === null) return 0;
  const items = Array.isArray(value) ? value : Object.values(value);
  return items.reduce<number>((total, item) => total + sum(item), 0);
}
const parsed: Json = JSON.parse('{"b":[1,2,{"c":null}],"a":"x","n":-1.5e3}');
console.log(parsed, sum(parsed));
const copy = clone(parsed);
console.log(equal(parsed, copy), parsed === copy, JSON.stringify(copy) === JSON.stringify(parsed));
if (copy !== null && typeof copy === "object" && !Array.isArray(copy)) {
  const inner = copy.b;
  if (Array.isArray(inner)) { inner.push("new"); inner[0] = [inner[1]]; }
  copy.a = { deep: { er: [true] } };
  delete copy.n;
}
console.log(copy, equal(parsed, copy));
console.log(JSON.stringify(copy, null, 2));
