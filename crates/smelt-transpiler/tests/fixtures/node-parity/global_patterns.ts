// A regex without `g` given to `replaceAll` or `matchAll` throws.
function attempt(run: () => string): string { try { return run(); } catch (e) { return e instanceof TypeError ? "TypeError: " + e.message : "other"; } }
const plain = /a/;
const flags: string = ["", "g"][0];
console.log(attempt(() => "aa".replaceAll(plain, "b")));
console.log(attempt(() => "aa".replaceAll(/a/y, () => "b")));
console.log(attempt(() => "aa".replaceAll(new RegExp("a", flags), "b")));
console.log(attempt(() => "aa".replaceAll(new RegExp("a", flags + "g"), "b")));
console.log(attempt(() => [..."aa".matchAll(plain)].length + ""));
function by(p: string | RegExp): string { return "aa".replaceAll(p, "b"); }
console.log(attempt(() => by("a")), attempt(() => by(/a/)), attempt(() => by(/a/g)));
