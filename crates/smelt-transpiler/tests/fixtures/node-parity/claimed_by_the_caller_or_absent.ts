export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
function get<T>(k: string): T | undefined { return src[k] as T | undefined; }
function some<T>(k: string): T | null { const v = src[k]; return v === undefined ? null : (v as T); }
const n = get<number>("b"); console.log(n, typeof n, [n]);
const s = some<string>("n"); console.log(s, typeof s);
console.log([get<string>("missing")], get<string>("none"), some<string>("missing"));
if (n !== undefined) console.log({ n });
