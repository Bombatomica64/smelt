// `structuredClone` of a record copies what a view left in it.
interface Num { v: number; w: string }
interface Wide { v: number | string; w: string }
interface Outer { inner: Num; label: string }
function rename(o: Wide, text: string): void { o.v = text; }

// Cloned at the record's own type and at the wider one.
const own: Num = { v: 1, w: "own" };
const wide: Wide = own;
rename(own, "text");
const typed: Num = structuredClone(own);
const seen: Wide = structuredClone(wide);
own.v = 2;
console.log(own.v, wide.v, seen.v, JSON.stringify(typed), typed === own);

// The clone is an object of its own, written on either side.
rename(typed, "again");
console.log(JSON.stringify(typed), JSON.stringify(own), JSON.stringify(seen));
typed.v = 3;
console.log(typed.v + 1, own.v + 1, seen.v);

// One held in another record, and one no view wrote.
const outer: Outer = { inner: { v: 4, w: "in" }, label: "outer" };
const plain = structuredClone(outer);
rename(outer.inner, "deep");
const written = structuredClone(outer);
console.log(JSON.stringify(plain), plain.inner.v + 1);
console.log(JSON.stringify(written), written.inner === outer.inner);
