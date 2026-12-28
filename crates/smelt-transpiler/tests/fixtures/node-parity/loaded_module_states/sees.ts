import * as NS from "./self-seen.ts";
import { take } from "./take.ts";
export function useIt(): string {
  try { return take(NS); } catch (e) { return (e as Error).name + ": " + (e as Error).message; }
}
