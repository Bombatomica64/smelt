// A generic record kept at other type arguments than it was made at is the same object there,
// also when one of its properties is a function over a type parameter.
export {};
type Kind = "a" | "b" | "c";
interface Matcher<I, K extends Kind = Kind> { variadic?: true; kind: K; hit(x: I): boolean; }
type AnyMatcher = Matcher<any, any>;
const isMatcher = (x: unknown): x is Matcher<unknown, Kind> => typeof x === "object" && x !== null && "hit" in x;
const some: AnyMatcher[] = [];
function split(pattern: unknown[]): [number, string] {
  let rest = 0;
  const from = some.length;
  for (const i of pattern.keys()) {
    const sub = pattern[i];
    if (isMatcher(sub) && sub.variadic) { some.push(sub); } else { rest++; }
  }
  return [rest, some.length > from ? some[from].kind + some[from].hit(1) + some[from].hit(2) : "none"];
}
const m: Matcher<number, "a" | "c"> = { variadic: true, kind: "a", hit: (x) => x === 1 };
console.log(split([1, m, "x"]), split([]));
const kept: AnyMatcher[] = [];
const keepAny = (matcher: AnyMatcher): void => { kept.push(matcher); };
keepAny(m);
m.kind = "c";
console.log(kept[0].kind);
kept[0].kind = "a";
kept[0].hit = (x) => x === 2;
console.log(m.kind, m.hit(1), m.hit(2));
m.hit = (x) => x > 5;
console.log(kept[0].hit(6), kept[0].hit(2));

interface Slot<T> { value: T; test?(value: T): string; }
const wide: Slot<number | string>[] = [];
const keep = (slot: Slot<number | string>): void => { wide.push(slot); };
const narrow: Slot<number> = { value: 3, test: (value) => `n${value}` };
keep(narrow);
wide.unshift(narrow);
console.log(wide.length, wide[0].value, wide[1].test?.(4));
wide[0].value = 8;
wide[1].test = (value) => `w${value}`;
console.log(narrow.value, narrow.test?.(5));
delete narrow.test;
console.log(wide[0].test === undefined, wide[0] === wide[1]);

interface Cell<T> { value: T; }
const cells: Cell<number | string>[] = [];
const cell: Cell<number> = { value: 1 };
cells.push(cell);
cells[0].value = 5;
cell.value += 1;
console.log(cell.value, cells[0].value);

// A property that is a function over the parameter: left out of the literal,
// copied to a name, and called through the name.
interface Check<T> { label: string; hit: (x: T) => boolean; next?: (x: T) => T; }
const checks: Check<any>[] = [];
const big: Check<number> = { label: "big", hit: (x) => x > 10 };
checks.push(big);
console.log(checks[0].next === undefined, big.next?.(1));
const hit = big.hit;
console.log(hit(11), hit(9), hit === big.hit);
big.next = (x) => x + 1;
const next = big.next;
console.log(next(4), next === big.next, checks[0].next?.(5));
function over(limit: number, check: Check<number>): number { const { hit: test } = check; const own = check.hit; return [limit, limit + 1].filter((x) => test(x) && own(x)).length; }
console.log(over(10, big));
// One function, whichever of the two records it is read from.
console.log(checks[0].hit === big.hit, checks[0].next === big.next, checks[0].hit === hit);
const always = (): boolean => true;
checks[0].hit = always;
console.log(big.hit(0), checks[0].hit === big.hit, big.hit === always, big.hit === hit);
