// An item a pattern takes past the end of a list is what `xs[i]` is there: the
// value its type gives a missing element where one is required, and absent where
// it is tested or printed.
class Point { x = 1; }
const lists = [[1, 2], [3]], points = [new Point()], names = ["a"], counts = [1];
function list(i: number): number[] { const [it] = lists.slice(i); return it; }
function plainList(i: number): number[] { const it = lists[i]; return it; }
function name(i: number): string { const [it] = names.slice(i); return it; }
function count(i: number): number { const [it] = counts.slice(i); return it; }
function point(i: number): Point { const [it] = points.slice(i); return it; }
function keyed(i: number): number[] { const { [i]: it } = lists; return it; }
function typed(i: number): string { const [it] = names.slice(i); const own: string = it; return own; }
function put(i: number): string { let own = "x"; const [it] = names.slice(i); own = it; return own; }
function size(of: number[]): number { return of.length; }
console.log(list(0), plainList(0), name(0), count(0), point(0).x, keyed(1));
console.log(JSON.stringify(list(9)), JSON.stringify(plainList(9)), JSON.stringify(name(9)), count(9), keyed(9) === undefined);
const [first] = lists.slice(9), { [9]: other } = lists;
console.log(first, other, first ? "row" : "none", other ? "row" : "none");
const [one] = lists, { [1]: next } = lists;
console.log(size(one), size(next));
console.log(JSON.stringify(typed(0)), JSON.stringify(typed(9)), JSON.stringify(put(0)), JSON.stringify(put(9)));
// A `null` that is there stays one, where the slot can hold it.
const some: (string | null)[] = [null, "a"];
function orNull(i: number): string | null { const [it] = some.slice(i); return it; }
console.log(orNull(0), orNull(1));
