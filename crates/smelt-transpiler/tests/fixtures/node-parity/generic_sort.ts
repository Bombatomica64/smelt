// The order of a sort without a comparator, or with one that may be absent.
function sorted<T>(xs: T[], by?: (a: T, b: T) => number): T[] { return [...xs].sort(by); }
function always<T>(xs: T[], by: (a: T, b: T) => number): T[] { return [...xs].sort(by); }
console.log(sorted([10, 9, 1]), sorted([10, 9, 1], (a, b) => a - b), sorted(["b", "a"]), sorted([true, false]));
function plain<T>(xs: T[]): T[] { return xs.sort(); }
console.log(plain([10, 9, 1]), plain(["b", "a", "é", "z"]), plain([true, false]));
function copied<T>(xs: T[], by?: (a: T, b: T) => number): T[] { return xs.toSorted(by); }
console.log(copied([10, 9, 1]), copied([10, 9, 1], (a, b) => b - a), copied(["b", "a"]));
function copyPlain<T>(xs: T[]): T[] { return xs.toSorted(); }
console.log(copyPlain([10, 9, 1]), copyPlain(["b", "a"]));
console.log(sorted([3, undefined, 20, 1]), sorted([3, undefined, 20, 1], (a, b) => a! - b!));
console.log(plain([3, undefined, 20, 1]), plain(["b", undefined, "a"]), plain([null, "z", undefined, "a"]));
console.log(copied([3, undefined, 20, 1]), copyPlain([undefined, 2, 10]));
const none: ((a: number, b: number) => number) | undefined = [1].length > 1 ? (a, b) => b - a : undefined;
console.log(sorted([10, 9, 1], none), copied([10, 9, 1], none));
console.log(plain([[2, 1], [10], [1, 5]]), plain([{ k: 1 }, { k: 0 }]), sorted([[3], [20]]));
class P { n: number; constructor(n: number) { this.n = n; } toString(): string { return "P" + this.n; } }
console.log(plain([new P(3), new P(20), new P(1)]).map((p) => p.n), sorted([new P(3), new P(20)]).map((p) => p.n));
const own = [5, 40, 3];
const back = plain(own);
console.log(own === back, own);
console.log(plain<number | null>([3, null, 20]), sorted<string | null>(["z", null, "a"]), sorted<number | null>([3, null, 20], (a, b) => (a ?? 0) - (b ?? 0)));
console.log(always([3, undefined, 20, 1], (a, b) => a! - b!), always(["b", "a"], (a, b) => (a < b ? -1 : 1)));
function pad<T>(xs: T[], x: T): string { xs[3] = x; xs.sort(); return typeof xs[3] + " " + typeof xs[0]; }
console.log(pad(["b"], "a"), pad([2], 1));
// The items need no type parameter for it.
console.log([3, undefined, 20, 1].sort(), [[2, 1], [10], [1, 5]].sort(), [{ k: 1 }, { k: 0 }].sort());
console.log([null, "z", "a"].sort(), ["z", undefined, "a", "v"].sort(), ["z", undefined, 1, "v"].sort());
console.log((["z", undefined, "a"] as unknown[]).sort(), [10, 9, 1].toSorted(none));
