// A key the other record keeps only as an optional value is absent when that is empty.
interface Loose<T> { v: T; note?: string; }
interface Seen<T> { v: T; note?: string; more?: number; }
function seen<T>(l: Loose<T>): Seen<T> { return l; }
function keys<T>(s: Seen<T>): string { return `${"note" in s} ${"more" in s} ${Object.keys(s).join()}`; }
const without: Loose<number> = { v: 1 }; const held: Loose<number> = { v: 2, note: "n" };
console.log(keys(seen(without)), keys(seen(held)));
