// A dictionary entry or optional property narrowed by a test, then changed through
// another name: text takes whatever is there, and a string method throws, inside a
// `try` of the same function too.
type U = number | string;
function text(a: Record<string, U>, b: Record<string, U>): string { if (typeof a["k"] === "string") { b["k"] = 4; return a["k"] + "!"; } return "no"; }
function gone(a: Record<string, U>, b: Record<string, U>): string { if (typeof a["k"] === "string") { delete b["k"]; return a["k"] + "!"; } return "no"; }
function inTry(a: Record<string, U>, b: Record<string, U>): string { if (typeof a["k"] === "string") { b["k"] = 4; try { return a["k"].toUpperCase(); } catch (e) { return (e as Error).name; } } return "no"; }
function plain(a: Record<string, U>): number { try { if (typeof a["k"] === "number") { return a["k"] * 2; } if (typeof a["k"] === "string") { return a["k"].length; } } catch (e) { return -1; } return 0; }
function opt(o: { v?: U }): string { try { if (typeof o.v === "string") return o.v.toUpperCase(); if (o.v !== undefined) return String(o.v + 1); return "none"; } catch (e) { return "threw"; } }
const r: Record<string, U> = { k: "x" }; console.log(text(r, r));
const s: Record<string, U> = { k: "x" }; console.log(gone(s, s));
const t: Record<string, U> = { k: "x" }; console.log(inTry(t, t));
console.log(plain({ k: 3 }), plain({ k: "abc" }), plain({}));
console.log(opt({}), opt({ v: 2 }), opt({ v: "q" }));
