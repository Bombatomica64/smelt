// `test` on a regexp read out of a dictionary: a module constant, a parameter,
// by name and by a run-time key. A `/g` one keeps its `lastIndex`.
const patterns = { zone: /[Z ]/i, sep: /[T ]/ };
const typed: Record<string, RegExp> = { zone: /z$/g };
function split(text: string): string[] { return text.split(patterns.sep); }
function zoned(text: string): boolean { return patterns.zone.test(text); }
function viaParam(p: Record<string, RegExp>, text: string): boolean { return p.zone!.test(text); }
function viaKey(p: Record<string, RegExp>, key: string, text: string): boolean { return p[key]!.test(text); }
function same(): boolean { return patterns.zone === patterns.zone; }
console.log(split("aTb").join(), zoned("1z"), zoned("1"), viaParam(patterns, "z"), viaKey(typed, "zone", "z"), viaKey(typed, "zone", "z"), same());
