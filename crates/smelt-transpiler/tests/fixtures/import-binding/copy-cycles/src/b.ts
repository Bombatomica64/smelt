import { K2 } from "./re.ts";

// `re` has not run: its copy of `Klass` is not initialized, whichever
// module runs first.
let early = "";
try {
  early = String(K2.n);
} catch (e) {
  early = (e as Error).name;
}

export function show(): string {
  return early + " " + String(new K2().v + K2.n);
}
