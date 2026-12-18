import type { Alias } from "./base.ts";

// A field type of overloaded call signatures, returning the class through the
// alias its module exports it under.
export interface Registrar {
  (name: string): Alias;
  (name: string, weight: number): Alias;
}
