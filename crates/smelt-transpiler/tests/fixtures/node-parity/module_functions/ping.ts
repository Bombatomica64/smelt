// Arrows of two modules that import each other.
import { pong } from "./pong.ts";
export const ping = (n: number): string => (n === 0 ? "ping" : pong(n - 1));
