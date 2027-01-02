// What a later operand changes by running code of the program: the earlier one keeps its value.
const box = { n: 1, text: "a" };
function pair(a: number | string, b: unknown): string { return a + " " + String(b) + " " + box.n; }
function* steps(): Generator<number, string, undefined> { box.n += 10; yield 1; box.n += 100; yield 2; return "end"; }
const it = steps();
console.log("next", pair(box.n, it.next().value));
console.log("collect", pair(box.n, [...steps()].length));
console.log("from", pair(box.n, Array.from(steps()).join()));
function first(a: number, [b, c]: number[]): string { return a + " " + b + c + " " + box.n; }
console.log("spread", first(box.n, [...steps()]));
const [d] = steps(); console.log("take", d, box.n);
const stop = new AbortController();
const heard: Event[] = [];
stop.signal.addEventListener("abort", (event) => { heard.push(event); box.n = 7; });
function fire(a: number, b: void): string { return a + " " + b + " " + box.n; }
console.log("abort", fire(box.n, stop.abort()));
const other = new AbortController();
other.signal.addEventListener("abort", () => { box.n = 70; });
console.log("dispatch", pair(box.n, other.signal.dispatchEvent(heard[0])));
