/** Where a use needs the dictionary's type, a value of another type throws; Node hands it on. One read that any value will do for answers as Node's. */
const d: Record<string, number> = { a: 1 }, o: any = d; o.a = "text"; o.n = null; const key = "a" + "", caught: string[] = [];
const report = (f: () => unknown): void => { try { console.log("ok", f()); } catch (e) { console.log((e as Error).name, (e as Error).message); } };
report(() => d.a); report(() => d[key] + 1); report(() => d.n); report(() => Object.values(d)); report(() => ({ ...d }).b); report(() => Object.keys(d)); report(() => d.none === undefined);
// A `try` right around the read catches it; a product converts the value.
const plain = (n: number): string => `${n}`;
try { console.log(d.a); } catch (e) { caught.push("field"); } try { console.log(d[key] * 2); } catch (e) { caught.push("product"); } try { console.log(plain(d[key])); } catch (e) { caught.push("key"); }
try { const all = Object.values(d); console.log(all.length); } catch (e) { caught.push("values"); } try { for (const [k, v] of Object.entries(d)) console.log(k, v); } catch (e) { caught.push("entries"); }
try { const n = d.n; if (n > 1) console.log(n); } catch (e) { caught.push("null"); } console.log(caught.join());
o.a = 2; delete o.n; console.log(d.a + 1, Object.values(d).length);
const texts: Record<string, string> = { a: "a" }; (texts as any).a = undefined; try { console.log(texts.a); } catch (e) { console.log((e as Error).name); }
const lists: Record<string, number[]> = { a: [1] }; (lists as any).a = [1, "x"]; try { console.log(lists.a); } catch (e) { console.log((e as Error).name); }
// So does one that hands the value on, or asks whether it is there.
const text: Record<string, number> = { a: 1, b: 2 }; (text as any).a = "x";
function given(k: string): string { try { return "given " + (text[k] ?? 0); } catch (e) { return "caught"; } }
function listed(from: Record<string, number>): string { try { const all = Object.values(from); return "all " + all.length; } catch (e) { return "caught"; } }
function optional(from: Record<string, number> | undefined): string { try { const n = from?.a; return n === undefined ? "none" : "some"; } catch (e) { return "caught"; } }
function asked(k: string): string { try { if (text[k] === undefined) return "none"; return "some"; } catch (e) { return "caught"; } }
console.log(given("a"), given("b"), listed(text), listed({ q: 1 }), optional(text), optional(undefined), asked("a"), asked("b"), asked("c"));
// Each value, read by its key, by `Object.values` and by `Object.entries`.
const each = (name: string, d: Record<string, unknown>, read: () => unknown, values: () => unknown, entries: () => unknown): void => { for (const f of [read, values, entries]) { try { console.log(name, f()); } catch (e) { console.log(name, (e as Error).name); } } };
const words: Record<string, string> = {}; (words as any).k = null; each("null at string", words, () => words.k, () => Object.values(words), () => Object.entries(words)); const sums: Record<string, number> = {}; (sums as any).k = null; each("null at number", sums, () => sums.k, () => Object.values(sums), () => Object.entries(sums));
(sums as any).k = "5"; each("text at number", sums, () => sums.k, () => Object.values(sums), () => Object.entries(sums)); (sums as any).k = true; each("boolean at number", sums, () => sums.k, () => Object.values(sums), () => Object.entries(sums)); (words as any).k = { x: 1 }; each("object at string", words, () => words.k, () => Object.values(words), () => Object.entries(words));
const flags: Record<string, boolean> = {}; (flags as any).k = null; each("null at boolean", flags, () => flags.k, () => Object.values(flags), () => Object.entries(flags)); (flags as any).k = 1; each("number at boolean", flags, () => flags.k, () => Object.values(flags), () => Object.entries(flags));
// A list is one object: it is not read as another list with "5" in it, which a typed write would go to.
const lists2: Record<string, string[]> = { a: ["a"] }; (lists2 as any).a = [5, "x"]; each("number in a list", lists2, () => lists2.a.push("y"), () => Object.values(lists2), () => Object.entries(lists2)); console.log(JSON.stringify(lists2));
// A list of the values has a number as text; `typeof`, `===` and a condition on one entry see the number.
(words as any).k = 5; each("number at string", words, () => words.k, () => Object.values(words), () => Object.entries(words)); console.log(typeof words.k, words.k === ("5" as string)); (words as any).k = 0; console.log(words.k ? "yes" : "no");
export {};
