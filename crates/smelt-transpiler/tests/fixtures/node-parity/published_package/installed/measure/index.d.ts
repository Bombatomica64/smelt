import type { Rounded } from "./lib/options.ts";
import type { Shape } from "./lib/shapes.ts";
export { log } from "./lib/log.js";
export * from "./lib/unused.js";
export * from "./lib/shapes.ts";
export declare function total(list: number[]): number;
export declare function area(box: { width: number; height?: number }): number;
export declare function keep<T>(value: T): T;
export declare function sumAll(first: number, second: number, third?: number): number;
export declare const pick: <T>(first: T, second: T) => T;
export declare function spare(left: number, right: number): number;
export declare const joined: (...parts: string[]) => string;
export interface WidestOptions<T> extends Rounded<T> {}
export declare function widest(drawn: Shape[], options?: WidestOptions<number>): number;
declare namespace standard {
  const inch: number;
}
export { standard as default };
