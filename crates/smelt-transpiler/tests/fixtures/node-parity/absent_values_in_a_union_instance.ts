// `null` and `undefined` as the type argument of a generic union: what is printed,
// written as JSON and compared keeps the one the source holds.
interface Some<T> { kind: "some"; value: T }
interface None { kind: "none" }
type Opt<T> = Some<T> | None;
class Holder<T> { item: Opt<T>; constructor(item: Opt<T>) { this.item = item; } }
type Chain<T> = { k: "end"; last: T } | { k: "more"; v: T; rest: Chain<T> };
interface Kept<T> { chain: Chain<T> }
function some<T>(value: T): Opt<T> { return { kind: "some", value }; }
function absent(): number | null { return null; }
function missing(): number | undefined { return undefined; }
const nothing: Opt<number | null> = some(absent());
const lost: Opt<number | undefined> = some(missing());
const chain: Chain<number | null> = { k: "more", v: null, rest: { k: "end", last: null } };
const kept: Kept<number | null> = { chain };
console.log(nothing, lost);
console.log(JSON.stringify(nothing), JSON.stringify(lost));
console.log(JSON.stringify(new Holder(nothing)), JSON.stringify(new Holder(lost)));
console.log(new Holder(nothing), [nothing], { nothing }, new Map([["k", nothing]]));
console.log(kept, JSON.stringify(kept));
console.log(chain.k === "more" ? [chain.v === null, chain.v === undefined, String(chain.v)] : []);
const erased: unknown = nothing;
console.log(erased, JSON.stringify(erased), Object.entries(nothing).join());
const maybe: number | undefined = Number("x");
const odd = Number("y");
console.log(maybe === odd, maybe === maybe);
