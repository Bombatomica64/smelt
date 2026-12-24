// `T | null` where `T` has an absence of its own, through every way to reach the function.
function draw<T>(items: T[]): T | null { return items.length === 0 ? null : items[items.length - 1]!; }
type Num = number;
// 1. A generic caller joins layers it cannot see.
function outer<U>(xs: U[]): U | null { return draw<U | null>(xs); }
function plain<U>(xs: U[]): U | null { return draw(xs); }
function tell(v: number | string | null | undefined): string { return v === null ? "null" : v === undefined ? "undefined" : String(v); }
console.log(tell(outer<number>([1])), tell(outer<number>([])));
console.log(tell(outer<number | undefined>([undefined])), tell(outer<number | undefined>([])), tell(outer<number | undefined>([2])));
console.log(tell(outer<number | null>([null])), tell(outer<number | null>([])), tell(outer<number | null>([3])));
console.log(tell(plain<number | undefined>([undefined])), tell(plain<number | null>([null])), tell(plain<number | undefined>([])));
// 2. Both absences come from the item.
type Both = number | null | undefined;
const both: Both[][] = [[null], [undefined], [], [4]];
for (const xs of both) { const r = draw(xs); console.log(tell(r), r === null, r === undefined, r ?? "none", tell(outer(xs))); }
// 3. The function handed on.
const f: (xs: (number | undefined)[]) => number | undefined | null = draw;
console.log(tell(f([undefined])), tell(f([])), tell(f([5])));
const lists: (number | undefined)[][] = [[undefined], [], [6]];
console.log(lists.map(draw).map(tell).join(), lists.map((xs) => draw(xs)).map(tell).join());
const g: (xs: (number | null)[]) => number | null = draw;
console.log(tell(g([null])), tell(g([])), tell(g([7])));
// 4. The body tests its own result.
function kind<T>(xs: T[]): string { const r = draw(xs); if (r === null) { return "null"; } else if (r === undefined) { return "undefined"; } return "value"; }
console.log(kind<number | undefined>([undefined]), kind<number | undefined>([]), kind<number | undefined>([1]));
console.log(kind<number | null>([null]), kind<number>([]), kind<Both>([undefined]), kind<Both>([null]));
