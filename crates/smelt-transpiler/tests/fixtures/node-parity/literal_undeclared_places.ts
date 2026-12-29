export {};
interface Sized { size: number; note?: string }
const own = { size: 1, extra: "x" };
const s: Sized = { ...own };
console.log(JSON.stringify(s), Object.keys(s).join());
const t: Sized = { ...own, size: 2 };
console.log(JSON.stringify(t));
const ret = (): Sized => ({ ...own, note: "n" });
console.log(JSON.stringify(ret()));
const list = [{ size: 5, extra: 1 } as Sized];
console.log(JSON.stringify(list));
const nested = { inner: { size: 6, deep: true } } as { inner: Sized };
console.log(JSON.stringify(nested));
const pick = (flag: boolean) => flag ? ({ size: 7, a: 1 } as Sized) : ({ size: 8, b: 2 } as Sized);
console.log(JSON.stringify([pick(true), pick(false)]));
