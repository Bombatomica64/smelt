type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
interface Config { name: string; data: Json; extra?: Json }
const config: Config = { name: "c", data: [1, [2]] };
console.log(config, config.extra === undefined);
config.extra = config.data; config.data = null;
console.log(config, config.extra);
const shared: Json[] = [1]; const holder: Json = [shared, shared]; shared.push(2);
console.log(holder, holder[0] === holder[1], holder.length);
const byName = new Map<string, Json>([["a", 1], ["b", [null]]]);
console.log(byName.get("b"), byName.get("z"), byName);
const flat = (value: Json): Json[] => (Array.isArray(value) ? value.flatMap(flat) : [value]);
console.log(flat([1, [2, [3, ["x", null]]]]));
function first<T>(items: T[]): T | undefined { return items[0]; }
const parsed: Json = JSON.parse("[1,{}]");
console.log(first([parsed]) === parsed, String([1, [2, 3]] as Json), `${"t" as Json}`);
const sorted = ([3, 1, 2] as Json[]).sort((a, b) => Number(a) - Number(b));
console.log(sorted, sorted.includes(2), sorted.indexOf(3));
function depth(value: Json): number {
  if (value === null) return 0;
  if (Array.isArray(value)) return 1 + Math.max(0, ...value.map(depth));
  if (typeof value === "object") return 1 + Math.max(0, ...Object.values(value).map(depth));
  return 0;
}

function kind(value: Json): string {
  if (value === null) return "null";
  if (typeof value === "boolean") return value ? "yes" : "no";
  if (typeof value === "number") return `number ${value + 1}`;
  if (typeof value === "string") return `text ${value.toUpperCase()}`;
  if (Array.isArray(value)) return `list of ${value.length}`;
  return `object of ${Object.keys(value).join()}`;
}

const data: Json = { a: [1, [2, "x"]], b: null, c: true, d: "text", e: {} };
console.log(depth(data), data);
console.log(JSON.stringify(data));
for (const [key, value] of Object.entries(data)) console.log(key, kind(value));
const list: Json[] = [1, "two", null, [3, false]];
list.push({ four: 4 });
console.log(list.map(kind).join("; "), list);
const alias: Json = list;
console.log(alias === list);
