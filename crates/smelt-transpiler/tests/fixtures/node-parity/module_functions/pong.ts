// Arrows of two modules that import each other.
import { ping } from "./ping.ts";
export const pong = (n: number): string => (n === 0 ? "pong" : ping(n - 1));
