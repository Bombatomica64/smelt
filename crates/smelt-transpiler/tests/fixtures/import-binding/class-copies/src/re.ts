import { Klass } from "./k.ts";

// A second name of an imported class, as a constant and as a re-export.
export const K2 = Klass;
export { Klass as K3 };

export function make(): number {
  return new K2().v + K2.n;
}
