// The text and the truth of a union of type parameters: those of the arm it holds.
function textOf<T, D>(x: T | null | undefined, d: D): string { const found = x ?? d; return String(found); }
function shown<T, D>(x: T | undefined, d: D): string { return `<${x ?? d}>`; }
function chosen<T, D>(x: T | undefined, d: D): string { const v = x ?? d; return v ? "yes" : "no"; }
function mixed<T>(x: T | undefined): string { const v = x ?? 3; return `${v}` + (v ? "!" : "?"); }
function listed<T>(x: T | undefined, xs: T[]): string { const v = x ?? xs; return `${v}`; }
console.log(textOf<number, string>(null, "d"), textOf(4, "d"), textOf(undefined, [1, 2]), textOf({ a: 1 }, 1), textOf(1e21, 0));
console.log(shown(undefined, true), shown("s", 1), shown<string, null>(undefined, null), shown(Symbol.name, 1));
console.log(chosen(0, 1), chosen(undefined, 1), chosen("", 1), chosen(undefined, ""), chosen([], 0), chosen<number, null>(undefined, null));
console.log(mixed(undefined), mixed(""), mixed([1, 2]), mixed(0));
console.log(listed(undefined, [1, 2]), listed("q", []));
function joined<T>(x: T | undefined, xs: T[]): string { const v = x ?? xs; return String(v); }
console.log(joined(undefined, [1, 2]), joined("q", []));
