import { total } from "./b.ts";
declare global { interface Array<T> { sum(this: number[]): number } }
export function early(): string { try { return String([1].sum()); } catch (e) { return (e as Error).message; } }
Array.prototype.sum = function (this: number[]) { return this.reduce((a, b) => a + b, 0); };
export const after = [1, 2].sum() + total;
