// A union of records with a generic value, one arm of which has only `undefined` there.
type State<T> = { matched: true; value: T } | { matched: false; value: undefined };
function first<T>(s: State<T>, other: T): T { return s.matched ? s.value : other; }
const s: State<string> = { matched: false, value: undefined };
console.log(first(s, "z"), first<string>({ matched: true, value: "q" }, "z"));
const n: State<number> = { matched: true, value: 3 };
console.log(first(n, 1) + 1, first<number>({ matched: false, value: undefined }, 5) + 1);
const zero: State<number> = { matched: true, value: 0 };
console.log(first(zero, 8), first<string>({ matched: true, value: "" }, "full") === "");
