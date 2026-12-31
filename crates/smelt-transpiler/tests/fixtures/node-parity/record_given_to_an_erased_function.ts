// The missing element that `crosses` hands to a list of another type erases the parameters
// of its callers. A record given to one of those is the caller's own object all the same.
interface Box<V> { value: V }
interface Shelf<V> { items: V[] }
interface Named<V> { name: string; value?: V; read?: (v: V) => V }
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
function clear<T, U>(box: Box<T>, items: T[], into: U[]): void { box.value = items[items.length]!; crosses(box.value, into); }
const one: Box<string> = { value: "a" };
clear(one, ["a"], ["b"]); console.log(one.value === undefined);
function each<T, U>(boxes: Box<T>[], items: T[], into: U[]): void { for (const box of boxes) box.value = items[items.length]!; crosses(items[items.length]!, into); }
const first: Box<string> = { value: "x" };
each([first], ["x"], ["y"]); console.log(first.value === undefined);
function length(box: Box<string>): number { clear(box, ["a"], ["b"]); try { return box.value.length; } catch (e) { return e instanceof TypeError ? -1 : -2; } }
console.log(length({ value: "abc" }));
function plain(box: Box<string>): string { try { clear(box, ["a"], ["b"]); return box.value.toUpperCase(); } catch { return "caught"; } finally { console.log("done"); } }
console.log(plain({ value: "abc" }));
function put<T, U>(shelf: Shelf<T>, items: T[], into: U[]): void { shelf.items = []; crosses(items[items.length]!, into); }
const shelf: Shelf<string> = { items: ["a"] };
put(shelf, ["a"], ["b"]); console.log(shelf.items.length);
function make(): Box<string> { const b: Box<string> = { value: "a" }; clear(b, ["a"], ["b"]); return b; }
console.log(make().value);
console.log(JSON.stringify(make()), make());
const u: unknown = make().value; console.log(u === undefined);
try { console.log("length " + make().value.length); } catch (e) { console.log("caught " + (e instanceof TypeError)); }
const again = make(); again.value = "z"; console.log(again.value, again.value.length);
console.log(make().value === undefined, make().value == null, make().value ?? "none", make().value ? "yes" : "no");
function fill<T, U>(named: Named<T>, items: T[], into: U[]): boolean { named.value = items[0]; crosses(items[9]!, into); return named.read ? named.read(items[0]!) === items[0] : false; }
const named: Named<number> = { name: "n", read: (v) => v }; console.log(fill(named, [4], ["x"]), named.value, named.value! + 1);
interface Row<V> { boxes: Box<V>[]; grid?: V[][] }
function reset<T, U>(row: Row<T>, items: T[], into: U[]): number { for (const box of row.boxes) box.value = items[items.length]!; row.boxes.push({ value: items[0]! }); row.grid?.[0]?.push(items[0]!); crosses(items[9]!, into); return row.boxes.length; }
const held: Box<string> = { value: "a" };
const row: Row<string> = { boxes: [held], grid: [["g"]] };
console.log(reset(row, ["n"], [1]), held.value === undefined, row.boxes[0] === held, row.boxes.length, row.boxes[1]!.value, row.grid);
