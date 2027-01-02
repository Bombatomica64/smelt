// A generic read by a key, where an assertion made an object that lacks some of its fields.
// The fields that are there and those that may not be have the same declared type.
interface Person { name: string; title: string; age: number; size: number }
const half = { title: "dr", age: 3 } as Person;
const whole: Person = { name: "ann", title: "ms", age: 4, size: 7 };

function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
function column<T, K extends keyof T>(rows: T[], key: K): T[K][] { return rows.map((row) => row[key]); }
function put<T, K extends keyof T>(o: T, k: K, value: T[K]): T { o[k] = value; return o; }

console.log(get(half, "name") === undefined, get(half, "title"), get(whole, "name"));
console.log(get(half, "size") ?? "no size", get(half, "age") + 1, get(whole, "size") + 1);
console.log(get(half, "name")?.length, get(half, "title")?.length);
console.log(column([half, whole], "title"), column([half, whole], "age"));
function named(p: Person): string { const n = get(p, "name"); return n === undefined ? "unnamed" : n; }
console.log(named(half), named(whole));
try { console.log(get(half, "name").toUpperCase()); } catch (error) { console.log(error instanceof TypeError); }

// The key from outside picks either kind.
const asked = JSON.parse('["name", "title", "age", "size"]') as (keyof Person)[];
for (const key of asked) console.log(key, get(half, key), get(whole, key));

put(half, "title", "prof");
put(half, "name", "bob");
console.log(half.name, half.title, get(half, "name"), named(half));

// A key typed as any name, in the signature too.
function any<T>(o: T, k: keyof T): T[keyof T] { return o[k]; }
console.log(any(half, "size"), any(half, "title"), any(whole, "size"));

// A key that is none of the names it claims, where the result has no room for a missing
// value: a use that needs the text throws.
const lie = JSON.parse('"nope"') as "title";
try { console.log(get(whole, lie).length); } catch (error) { console.log(error instanceof TypeError); }
const outside = get(whole, JSON.parse('"title"') as "title");
console.log(outside.length);

// Every field may be missing: no body is typed.
const empty = {} as { n: number };
console.log(get(empty, "n"), get(empty, "n") ?? "none");
export {};
