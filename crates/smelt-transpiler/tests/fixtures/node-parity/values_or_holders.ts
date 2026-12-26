// The text and the truth of a value that is a `T` or something holding one.
interface Slot<T> { held: T | T[]; }
function read<T>(s: Slot<T>): string { return `${s.held}` + (s.held ? "+" : "-"); }
function each<T>(xs: (T | T[])[]): string { let out = ""; for (const x of xs) { out += `${x};`; if (!x) out += "!"; } return out; }
function first<T>(xs: (T | T[])[]): string { const x = xs[0]; return "" + x + (x ? "+" : "-"); }
function two<T, U>(a: T | U[], b: U | T[]): string { return `${a}/${b}` + (a ? 1 : 0) + (b ? 1 : 0); }
console.log(read({ held: 1 }), read({ held: [1, 2] }), read({ held: "" }), read<string>({ held: [] }));
console.log(each([1, [2, 3], 0]), each<string>(["a", [], ["b", "c"], ""]), each<number | null>([null, [null, 1]]));
console.log(first([[1, 2]]), first([0]), first<string>([]), first<string | undefined>([undefined]));
console.log(two(1, "a"), two<number, string>(["x"], [1, 2]), two<string, number>("", [""]), two<number, number>([], 0));
class Tag { constructor(id: number) { this.id = id; } id: number; toString(): string { this.id += 1; return `tag${this.id}`; } }
function text<T>(x: T | undefined, xs: T[]): string { const v = x ?? xs; return `${v}|` + String(v) + (v ? "+" : "-") + (!v ? "n" : "y"); }
function plus<T>(x: T | undefined, xs: T[]): string { const v = x ?? xs; return "a" + v + "b"; }
function pair<T>(x: T | undefined, p: [T, T]): string { const v = x ?? p; return `${v}` + (v ? "+" : "-"); }
function deep<T>(x: T | undefined, xs: T[][]): string { const v = x ?? xs; return `${v}` + (v ? "+" : "-"); }
function recOf<T>(x: T | undefined, r: { a: T }): string { const v = x ?? r; return `${v}` + (v ? "+" : "-"); }
function kept<T>(x: T | undefined, xs: T[]): number { const v = x ?? xs; const t = `${v}`; xs.push(xs[0]); return t.length + `${v}`.length + xs.length; }
const tag = new Tag(1);
console.log(text(undefined, [1, 2]), text(0, [1]), text("", ["a"]), text(undefined, [tag, tag]), tag.id);
console.log(text<number | null>(undefined, [null, 1]), text<number | undefined>(undefined, [undefined, 1]), text(undefined, [true, false]));
console.log(plus(undefined, [1.5, 1e21]), plus(undefined, [tag]), plus(tag, []), tag.id, plus(undefined, [{ a: 1 }]));
console.log(pair(undefined, [1, 2]), pair("q", ["a", "b"]), pair(undefined, [tag, tag]), tag.id);
console.log(deep(undefined, [[1], [2, 3]]), deep(undefined, [[tag]]), tag.id, deep(0, []));
console.log(kept(undefined, [1, 2]), kept("abc", ["d"]));
