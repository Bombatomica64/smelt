/** Writes the pass guards in its less common places: an object of the module that a function
 *  changes, an operation that can throw by itself, and a typed array, which ignores them. */
function t(f: () => unknown): string { try { const r = f(); return "ok " + JSON.stringify(r); } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
const held: { a: number; b?: number } = { a: 1 }, table: Record<string, number> = { a: 1 }, items = [3, 1, 2], open = { a: 1 };
let current: { a: number } = { a: 1 };
function write(): number { held.a = 2; return held.a; }
function add(): number { table["b"] = 2; return table["b"]!; }
function at(): number { items[0] = 9; return items[0]!; }
function other(): number { open.a = 5; return open.a; }
function now(): number { current.a += 1; return current.a; }
Object.freeze(held); Object.freeze(table); Object.freeze(items); Object.freeze(current);
console.log(t(write), t(add), t(at), t(other), t(now)); current = { a: 7 }; console.log(t(now), held.a, items);
const sorted = Object.freeze([3, 1, 2]) as number[], loose = [3, 1, 2];
const fail = (_a: number, _b: number): number => { throw new Error("compared"); };
console.log(t(() => loose.sort(fail)), t(() => sorted.sort((a, b) => a - b)));
function tried(): string { try { sorted.sort((a, b) => a - b); return "sorted"; } catch (e) { return "caught " + (e as Error).message; } }
console.log(tried(), sorted);
const row = Object.freeze([1, 2, 3, 4, 5]) as number[];
console.log(t(() => row.copyWithin(1, 0, 3)), t(() => row.copyWithin(0, 1)), t(() => row.copyWithin(2, 2, 2)));
const shut: any = Object.freeze({ a: 1 }), counts = Object.freeze({ a: 1 }) as Record<string, number>, from: Record<string, number> = { a: 2 };
function each(): string[] {
  const seen: string[] = [];
  try { Object.assign(shut, from); seen.push("assigned"); } catch (e) { seen.push((e as Error).message); }
  try { Object.assign(counts, from); seen.push("assigned"); } catch (e) { seen.push((e as Error).message); }
  try { Object.defineProperty(shut, "a", { value: 3 }); seen.push("defined"); } catch (e) { seen.push((e as Error).message); }
  try { Object.setPrototypeOf(shut, from); seen.push("set"); } catch (e) { seen.push((e as Error).message); }
  try { Object.freeze(bytes as any); seen.push("frozen"); } catch (e) { seen.push((e as Error).message); }
  return seen;
}
const bytes = new Uint8Array(2), none = new Uint8Array(0); Object.preventExtensions(bytes); Object.freeze(none);
console.log(t(() => { bytes[1] = 4; bytes[5] = 4; return [bytes[1], bytes.length]; }), t(() => { none[0] = 1; return none.length; }));
console.log(each());
export {};
