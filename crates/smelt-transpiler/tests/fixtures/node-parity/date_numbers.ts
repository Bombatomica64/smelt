// `Date.now()` and `Date.UTC()` answer numbers: they divide, scale and hold fractions.
const t = 1500; const now = Date.now;
const same = (f: (x: number) => number): number => { const a = Date.now(); return f(a - a + 1500); };
console.log("number", same((x) => x / 1000), same((x) => x * 0.5), same((x) => x % 0.7), same((x) => x - 0.25), same((x) => x ** 0.5));
const a = Date.now(); const z = a - a;
console.log((z + 1500) / 1000, (z + 3) * 0.5, (z + 7) % 2.5, 1 / (z + 4), (z + 1) / 3, -(z + 3) / 2);
const u = Date.UTC(1970, 0, 1, 0, 0, 1);
console.log(u, u / 7, (u + 500) / 1000, u * 0.0005, u % 0.3, Date.UTC(1970, 0) + 0.5);
console.log(Date.UTC(NaN, 0), Date.UTC(2020, NaN), Date.UTC(1e9, 0), Number.isNaN(Date.UTC(Infinity, 1)), Date.UTC(NaN, 0) / 2, Date.UTC(NaN, 1) || "none", typeof Date.UTC(1970, 1));
const q = now(); console.log((q - q + 1500) / 1000, typeof now(), typeof now);
function elapsed(clock: () => number): number { const s = clock(); return (s - s + 1500) / 1000; }
console.log(elapsed(Date.now), elapsed(() => Date.now()), [0].map(Date.now).map((n) => (n - n + 5) / 2));
interface Span { start: number; end: number }
const span: Span = { start: Date.UTC(1970, 0, 1), end: Date.UTC(1970, 0, 1, 0, 0, 2) };
console.log(span, JSON.stringify(span), (span.end - span.start) / 1500); span.end = 0.5; console.log(span.end); span.start = Date.now(); span.start = 1.25; console.log(span);
const marks = [Date.UTC(1970, 0, 1), Date.UTC(1970, 0, 1, 0, 0, 1)]; marks.push(0.5); console.log(marks, JSON.stringify(marks), marks[1]! / 3);
let last = Date.now(); last = 0.5; console.log(last); let total = Date.now(); total -= total; total += 0.75; total /= 2; console.log(total); let c = Date.UTC(1970, 0, 1); c++; c += 0.5; console.log(c);
const best = Date.now() > 0 ? 0.5 : Date.now(); console.log(best); const held = new Map<string, number>([["a", Date.UTC(1970, 0, 1)]]); held.set("a", 2.5); console.log(held);
class Timer { started = Date.UTC(1970, 0, 1); lap(): number { return (this.started + 1500) / 1000; } } const w = new Timer(); console.log(w.lap(), w); w.started = 0.5; console.log(w.started);
const from = Date.UTC(1970, 0, 1); const text = `${(from + 1500) / 1000}s ${((from + 1234) / 1000).toFixed(2)}`; console.log(text, Math.round((from + 1500) / 1000), Math.max(from, 0.5), Math.floor((from + 1500) / 1000));
console.log(new Date(Date.UTC(2020, 1, 30)).toISOString(), new Date(Date.now() - Date.now()).getTime() <= 0, new Date(u + 0.9).getTime(), new Date(NaN).getTime(), new Date(2020, NaN).getTime(), new Date(1970, 0).getTime() % 1);
const o: any = Date.UTC(1970, 0, 1, 0, 0, 1); console.log(o / 400, o === 1000, Object.is(Date.UTC(1970, 0, 1), 0)); const pair: [number, string] = [Date.UTC(1970, 0, 1), "x"]; pair[0] += 0.5; console.log(pair, t);
const clock = Date.now; const at = clock(); console.log(-(at - at), Object.is(-(at - at), -0), [Date.now() * 0].map((n) => Object.is(-n, -0)), Object.is(-Date.UTC(1970, 0), -0));
export {};
