// Arrows of two modules that import each other.
import { rally } from "./pong.ts";
export const serve = (n: number): string => (n === 0 ? "ping" : rally(n - 1));
