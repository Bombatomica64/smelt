import { log } from "./log.ts";
log("m runs");
export const a = 1;
export let count = 0;
export function up(by: number): number { count += by; return count; }
export class Shape { constructor(readonly w: number) {} area(): number { return this.w * 2; } }
export function same<T>(x: T): T { return x; }
export const list = [1, 2, 3];
