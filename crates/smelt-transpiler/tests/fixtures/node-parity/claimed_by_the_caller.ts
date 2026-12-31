export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
function get<T = unknown>(o: Record<string, unknown>, k: string): T { return o[k] as T; }
const s = get<string>(src, "missing"); console.log(s, typeof s, [s], { s });
const n = get<number>(src, "b"); console.log(n, typeof n, [n]);
console.log([get<string>(src, "missing")], { z: get<string>(src, "missing") }, get<string>(src, "none"));
try { console.log(get<string>(src, "missing").length); } catch (e) { console.log(e instanceof TypeError); }
console.log(get<string>(src, "b").length, get<number>(src, "n") + 1);
