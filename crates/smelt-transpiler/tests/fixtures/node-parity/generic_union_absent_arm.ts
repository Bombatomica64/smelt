// A union of records with a generic value, one arm of which has only `undefined` there.
type State<T> = { matched: true; value: T } | { matched: false; value: undefined };
function first<T>(s: State<T>, other: T): T { return s.matched ? s.value : other; }
const s: State<string> = { matched: false, value: undefined };
console.log(first(s, "z"), first<string>({ matched: true, value: "q" }, "z"));
const n: State<number> = { matched: true, value: 3 };
console.log(first(n, 1) + 1, first<number>({ matched: false, value: undefined }, 5) + 1);
const zero: State<number> = { matched: true, value: 0 };
console.log(first(zero, 8), first<string>({ matched: true, value: "" }, "full") === "");

// A missing element is absent where the parameter admits it, in a generic union and in a plain one.
function told<T>(value: T[] | string | undefined, other: T): string {
  return value === undefined ? "undefined" : typeof value === "string" ? "text " + value : "list " + String([...value, other]);
}
function toldPlain(value: number | string | undefined): string {
  return value === undefined ? "undefined" : String(value);
}
const lists: number[][] = [[1]], words: string[] = ["w"], counts: number[] = [4];
for (const at of [0, 1, 0.5]) {
  console.log(told(lists[at], 2), told(words[at], 2), toldPlain(counts[at]), toldPlain(words[at]));
}
