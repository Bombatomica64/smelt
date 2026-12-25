// An imported module that starts a promise at its top level and does not wait for it.
import { seen } from "./other.ts";
console.log(seen.length);
