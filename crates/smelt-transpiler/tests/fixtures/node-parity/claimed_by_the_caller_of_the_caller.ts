export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
function get<T>(k: string): T { return src[k] as T; }
function through<U>(k: string): U { return get<U>(k); }
function orElse<U>(k: string, other: U): U { return get<U | undefined>(k) ?? other; }
function first<U>(k: string): U { const held = get<U>(k); return held; }
console.log([through<string>("missing")], [first<number>("b")], orElse("missing", "other"), orElse<string>("b", "x"));
