// A record reaches the type it is read as through two types between, one of them
// generic. `nested_views_declared_in_reverse` is this program with the types declared
// the other way round.
interface Start { name: string; inner: { at: Core } }
interface Second { name: string; inner: { at: Wide } }
interface Third<T> { name: T; inner: { at: Some } }
interface End { inner: { at: Last } }
interface Core { x: number; y: number; z: number }
interface Wide { x: number; y: number; note?: string }
interface Some { x: number; note?: string }
interface Last { note?: string }

const start: Start = { name: "s", inner: { at: { x: 1, y: 2, z: 3 } } };
const second: Second = start;
const third: Third<string> = second;
const end: End = third;
console.log(end === start as End, end.inner === start.inner, end.inner.at === start.inner.at);
console.log(end.inner.at.note, "note" in end.inner.at, "note" in start.inner.at);

// Written from the first type, a middle one and the last.
start.inner.at.x = 10;
console.log(second.inner.at.x, third.inner.at.x);
third.inner.at.x += 1;
second.inner.at.y = 20;
console.log(start.inner.at, third.inner.at.x);
end.inner.at.note = "end";
console.log(second.inner.at.note, third.inner.at.note, "note" in start.inner.at);
third.name = "t";
console.log(start.name, second.name);

// Another record is written below a property.
const other: Core = { x: 5, y: 6, z: 7 };
start.inner.at = other;
console.log(end.inner.at === other as Last, third.inner.at.x, end.inner.at.note);
const whole = { x: 8, y: 9, z: 10, note: "new" };
third.inner = { at: whole };
console.log(start.inner.at.x, start.inner.at.y, end.inner.at.note, end.inner === third.inner);

// Read through functions, one for each type between.
function last(end: End): string { return end.inner.at.note ?? "none"; }
function between<T>(third: Third<T>): string { third.inner.at.x *= 2; return last(third); }
function first(second: Second): string { second.inner.at.y *= 2; return between(second); }
const again: Start = { name: "a", inner: { at: { x: 3, y: 4, z: 5 } } };
console.log(first(again), again);
