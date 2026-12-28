import { times } from "./math.ts";
declare global {
  interface Array<T> { sum(this: number[]): number; chunk(size: number): T[][]; readonly first: T | undefined }
  interface Function { tagged(): string }
}
let calls = 0;
export const count = () => calls;
Array.prototype.sum = function (this: number[]) { calls++; return this.reduce((a, b) => a + b, 0); };
Array.prototype.chunk = function (size) {
  const out = [];
  for (let i = 0; i < this.length; i += times(size, 1)) out.push(this.slice(i, i + size));
  return out;
};
Object.defineProperty(Array.prototype, "first", { get: function (this: unknown[]) { return this[0]; }, configurable: true });
Function.prototype.tagged = function () { return "fn"; };
