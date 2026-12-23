// The type a literal is given where a type parameter is asked for.
interface HasLen { len: number; label(): string }
function longest<L extends HasLen>(a: L, b: L): L { return a.len >= b.len ? a : b; }
function longestOf<L extends HasLen>(items: L[]): L { return items.reduce((a, b) => (a.len >= b.len ? a : b)); }
function tap<T>(value: T, use: (value: T) => void): T { use(value); return value; }
function same<T>(value: T): T { return value; }
console.log(longest({ len: 1, label: () => "one" }, { len: 2, label: () => "two" }).label());
console.log(longestOf([{ len: 3, label: () => "three" }, { len: 2, label: () => "two" }]).label());
console.log(tap({ a: 1, b: 2 }, (value) => { value.a += 5; console.log(value.a + value.b); }).a);
const kept = same({ a: 1, b: 2 });
kept.a = 7;
console.log(kept.a + kept.b, JSON.stringify(kept));
const typed: { a: number; b: number } = same({ a: 3, b: 4 });
typed.b = 9;
console.log(typed.a, typed.b, JSON.stringify(typed));
