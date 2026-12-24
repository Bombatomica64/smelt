import { register } from "./registry.ts";

export interface WeekOptions { weekStartsOn: number }
export interface Locale {
  code: string;
  options: WeekOptions;
  months: string[];
}

// Members computed when the module runs, at a named type.
function makeOptions(weekStartsOn: number): WeekOptions {
  return { weekStartsOn };
}
export const de: Locale = { code: "de", options: makeOptions(1), months: ["Jan"] };

// Plain literals: one exported by its declaration, one by a specifier.
export const en: Locale = { code: "en", options: { weekStartsOn: 0 }, months: ["Jan", "Feb"] };
const fr: Locale = { code: "fr", options: { weekStartsOn: 1 }, months: [] };
export { fr, fr as french };
export default en;

export function optionsOf(locale: Locale): WeekOptions { return locale.options; }
export function frenchOptions(): WeekOptions { return fr.options; }

// The initializers run in source order, once.
export const order: string[] = [];
function step(name: string): WeekOptions {
  order.push(name);
  return { weekStartsOn: order.length };
}
export const first = { made: step("first"), tag: "f" };
export const second = { made: step("second"), tag: "s" };
register("locales");
