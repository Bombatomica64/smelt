// A method of an object literal that has a `this` parameter, its own or that of the
// type its place expects, runs on what its call names.
const own = { n: 3, show(this: { n: number }, t: string): string { return `${t}${this.n}`; } };
console.log(own.show("a"), own.show.call({ n: 9 }, "b"));
const first = { n: 1, inc(this: { n: number }, by: number): number { this.n += by; return this.n; } };
const second = { n: 100, inc: first.inc };
console.log(second.inc(1), second.n, first.n, first.inc(1), first.n);
interface Shown { n: number; show(this: Shown, t: string): string }
const shown: Shown = { n: 3, show(t) { return `${t}${this.n}`; } };
type Written = { n: number; show: (this: { n: number }, t: string) => string };
const written: Written = { n: 4, show: function (t) { return `${t}${this.n}`; } };
console.log(shown.show("c"), written.show("d"), written.show.call(shown, "e"));
// Without one it keeps the object it is written in.
const plain = { n: 5, get double(): number { return this.n * 2; }, add(by: number): number { this.n += by; return this.n; } };
console.log(plain.add(2), plain.n, plain.double);
export {};
