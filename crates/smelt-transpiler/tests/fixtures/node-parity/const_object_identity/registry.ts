// A cycle: this module is evaluated before the one it imports from.
import { fr, type WeekOptions } from "./locales.ts";

export interface Entry { names: string[]; last: { name: string } }
export const entry: Entry = { names: [], last: { name: "" } };
export function register(name: string): void {
  entry.names.push(name);
  entry.last.name = name;
}
export function lateOptions(): WeekOptions { return fr.options; }
register("registry");
