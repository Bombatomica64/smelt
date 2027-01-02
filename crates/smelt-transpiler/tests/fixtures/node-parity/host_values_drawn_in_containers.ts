// Objects that a console draws by more than their own properties, alone and inside
// every container.
async function late(): Promise<number> { return 1; }
function* steps(): Generator<number> { yield 1; }
async function* later(): AsyncGenerator<number> { yield 1; }
const r = /a\/b/gi; const p = Promise.resolve([1, 2]); const t = new Uint8Array([1, 2]);
const u = new URL("http://a:b@x.org:81/p/q?z=1#h"); const w = new WeakMap<object, number>(); const ws = new WeakSet<object>();
console.log(r, t, u); console.log(p); console.log(late()); console.log(steps()); console.log(later()); console.log(w, ws);
console.log([r], [t], [p], [steps()], [later()], [w], [ws], [u]);
console.log({ r }, { t }, { p }, { g: steps() }, { w }, { ws });
console.log(new Map([["r", r]]), new Map([["p", p]]), new Set([r]), new Map([["g", steps()]]));
const pair: [RegExp, number] = [r, 1]; console.log(pair, [[r]], [[t]], [[p]]);
const maybe: RegExp | undefined = Math.random() < 2 ? r : undefined; console.log(maybe);
const list: RegExp[] | undefined = Math.random() < 2 ? [r] : undefined; console.log(list);
const soon: Promise<number[]> | null = Math.random() < 2 ? p : null; console.log(soon);
const any: unknown = Math.random() < 2 ? { a: [1, { b: r }] } : undefined; console.log(any, [any]);
console.log([new Promise<number>(() => {})], new Promise<number>(() => {}));
const bad = Promise.reject(new RangeError("no").message); bad.catch(() => {}); console.log([bad]);
console.log({ a: { b: { c: { r } } } }, { a: { b: { r, p, t, g: steps(), w } } });
console.log([new Float64Array([1.5, -0])], [new BigInt64Array(2)], [new Uint8Array(8)], [new Int8Array([-1, 100, 3, 4, 5, 6, 7])]);
console.log([new Uint8Array(120)], new Uint8Array(0), [new Uint8Array(0)]);
console.log([Promise.resolve("a long text that is long enough to break the line, a long text that is long")]);
console.log("%s %o %j", "x", [1], { r: 1 });
class Box { at = /x/; wait = Promise.resolve(1); } console.log(new Box(), [new Box()]);
const big: bigint | undefined = Math.random() < 2 ? 10n : undefined; console.log(big);
console.log({ a: { b: u } }, { a: { b: { c: u } } });
console.log([Buffer.from([1, 2])], Buffer.from([]));
const mark = Symbol("q"); console.log(mark, [mark], new Set([mark]), new Map([[mark, 1]]));
const wide: [number, string, number, string, number, string, number, string, number, string, number, string, number] = [1, "a", 2, "b", 3, "c", 4, "d", 5, "e", 6, "f", 7];
console.log(wide);
