// single entries of an object with named properties, beside every way the object can differ from its type
class Tally { [key: string]: number; size = 0; }
function count(words: string[]): Tally { const t = new Tally(); for (const w of words) { t[w] = (t[w] ?? 0) + 1; t.size++; } return t; }
const t = count(["a", "b", "a", "size", "a"]); console.log(JSON.stringify(t), t["size"], t.a, t["none"]);
// a value of another type kept under an undeclared key, then replaced
const loose = t as unknown as { [k: string]: unknown }; loose["a"] = "text"; loose.c = [1]; const ka: string = "a";
console.log(Object.keys(t).join(), typeof (t as { [k: string]: unknown })[ka]);
t[ka] = 7; console.log(t[ka], t.a, JSON.stringify(t)); t.c = 2; console.log(t["c"], Object.keys(t).join());
// deleted, written again, and written while it is walked
delete t["b"]; console.log(t["b"], "b" in t); t["b"] = 1; console.log(Object.keys(t).join());
for (const k in t) { t[k] = (t[k] ?? 0) * 2; } console.log(JSON.stringify(t));
let sum = 0; for (let i = 0; i < 100; i++) { const k = `k${i % 5}`; t[k] = (t[k] ?? 0) + i; sum += t[k]!; } console.log(sum, Object.keys(t).length, t.k3);
// the receiver is the one there was when the access began
let cur: Tally = count(["x"]); const first = cur; function next(): number { cur = count(["y", "y"]); return 5; } cur["x"] = next(); console.log(first.x, cur.y, cur["x"]);
// objects, lists and functions as the entries keep what they are
interface Nodes { [id: string]: { n: number } | number[] | undefined; root: { n: number } } const g: Nodes = { root: { n: 1 } }; const one = { n: 2 }; g["one"] = one; one.n = 3; const got = g["one"]; console.log(got === one, JSON.stringify(g)); const l = [1]; g.l = l; l.push(2); console.log(JSON.stringify(g["l"]), g["l"] === l);
interface Calls { [name: string]: (n: number) => number; id: (n: number) => number } const calls: Calls = { id: (n) => n }; calls["twice"] = (n) => n * 2; console.log(calls["twice"]!(4), calls["id"]!(3), calls.twice === calls["twice"]);
function read<T>(o: { [k: string]: T | string; name: string }, k: string): T | string | undefined { return o[k]; } console.log(read<number>({ name: "n", q: 4 }, "q"), read<number>({ name: "n" }, "name"));
class Cell<T> { [k: string]: T | number; at = 0; } function put<T>(c: Cell<T>, k: string, v: T): Cell<T> { c[k] = v; c.at++; return c; } const cell = put(put(new Cell<string>(), "p", "v"), "p", "w"); console.log(cell["p"], cell.at, cell["at"], Object.keys(cell).join());
