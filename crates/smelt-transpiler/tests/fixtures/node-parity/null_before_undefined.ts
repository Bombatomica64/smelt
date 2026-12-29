// `=== null` first, then `=== undefined`, on a bare type parameter and on plain optionals.
function bare<T>(v: T | undefined, w: T): string { return v === null ? "null" : v === undefined ? "undefined" : "value"; }
function guard<T>(v: T | undefined): string { if (v !== null) { return v === undefined ? "undefined" : "value"; } return "null"; }
function optional<T>(w: T, v?: T): T | string { if (v === null) { return "null"; } return v ?? "none"; }
function plain(v: number | undefined | null): string { return v === null ? "null" : v === undefined ? "undefined" : String(v + 1); }
const n = JSON.parse("null") as number | null; const nw = JSON.parse("3") as number | null;
console.log(bare<number | null>(n, nw), bare<number | null>(undefined, nw), bare<number | null>(nw, nw), bare(undefined, 1));
console.log(guard<number | null>(n), guard<number | null>(undefined), guard("a"));
console.log(optional<number | null>(nw, n), optional<number | null>(nw), optional(1, 2));
console.log(plain(null), plain(undefined), plain(1));
export {};
