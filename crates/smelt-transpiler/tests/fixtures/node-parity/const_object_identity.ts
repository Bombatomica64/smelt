// A module constant is one object, under every name another module reaches it
// by: an import, a default import, a namespace, a re-export, a renamed export.
import english, { type Locale, type WeekOptions } from "./locales.ts";
import * as locales from "./locales.ts";
import { de, en, fr, french, optionsOf, frenchOptions, order, first, second, registry } from "./index.ts";
import { entry, lateOptions } from "./registry.ts";

// One inner object under every name that reaches it.
console.log(de.options === de.options, en.options === en.options, fr.options === fr.options);
console.log(locales.de.options === de.options, english.options === en.options, french.options === fr.options);
console.log(optionsOf(de) === de.options, frenchOptions() === fr.options, lateOptions() === french.options);
console.log(de.options === fr.options, en.months === english.months, en.months === de.months);

// A write through one name is read through the others.
frenchOptions().weekStartsOn = 6;
optionsOf(english).weekStartsOn = 3;
locales.en.months.push("Mar");
console.log(fr.options.weekStartsOn, french.options.weekStartsOn, lateOptions().weekStartsOn);
console.log(en.options.weekStartsOn, english.months.length, en.months.join());

// Collections find the object, not an equal one.
const options: WeekOptions[] = [de.options, en.options, { weekStartsOn: 6 }];
const byOptions = new Map<WeekOptions, string>([[fr.options, "fr"], [de.options, "de"]]);
const all: Locale[] = [en, de];
console.log(options.indexOf(optionsOf(en)), options.includes(fr.options), options.lastIndexOf(de.options));
console.log(byOptions.get(lateOptions()), byOptions.get(en.options), new Set([de.options, all[1]!.options]).size);

// Initializers that run code run once, in order; so does the import cycle.
console.log(order.join(), first.made.weekStartsOn, second.made.weekStartsOn, first.made === first.made);
console.log(entry.names.join(), entry.last.name, registry.entry.last === entry.last, registry.entry.names === entry.names);
