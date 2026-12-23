export const point = { x: 1, label: "p" };
export const counter = { k: 1 };
export const nested = { inner: { n: 1, tag: "t" }, on: true };
export const rows = [{ id: 1, name: "a" }, { id: 2, name: "b" }];
export const widened = { a: 1, note: "w" };
const settings = { depth: 1, mode: "fast" };
export { settings as options };
const fallback = { code: 7, text: "seven" };
export default fallback;
export const keyed = { one: 1, two: "2" };
export const loose = { p: 1, q: "q" };
export function read(): string {
  return `${point.x}${point.label} ${counter.k} ${nested.inner.n} ${rows[0].id} ${settings.depth} ${fallback.code}`;
}
