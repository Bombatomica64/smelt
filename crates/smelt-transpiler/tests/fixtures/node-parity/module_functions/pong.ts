// Arrows of two modules that import each other.
import { serve } from "./ping.ts";
export const rally = (n: number): string => (n === 0 ? "pong" : serve(n - 1));
