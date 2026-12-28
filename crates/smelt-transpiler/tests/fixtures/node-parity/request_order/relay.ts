// Generic functions that ask for one of another module at their own parameter.
import { kept, limited, repeated, type Step } from "./depot.ts";
export function twoOf<W>(item: W): W[] { return repeated(2, item); }
export function firstStep<W>(item: W): Step<W> { return limited<W>(1)(kept(item)); }
