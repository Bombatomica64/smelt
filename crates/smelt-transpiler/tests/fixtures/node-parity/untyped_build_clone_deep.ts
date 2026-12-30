export {};
type Inner = { n: number };
type Plain = { inner: Inner; size: number };
const raw: any = { value: { d: 1 }, size: 2, inner: { extra: "e", n: 1 } };
const p: Plain = raw;
const c = structuredClone(p);
c.inner.n = 7;
raw.value.d = 5;
console.log(JSON.stringify(c), JSON.stringify(p));
