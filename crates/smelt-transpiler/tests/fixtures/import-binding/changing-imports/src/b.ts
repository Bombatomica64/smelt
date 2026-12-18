import { count } from "./a.ts";

// Each copies the value `count` holds here; a later `bump()` changes none.
export default count;
export const snap = count;
const local = count;
export function localSnap(): number {
  return local;
}
