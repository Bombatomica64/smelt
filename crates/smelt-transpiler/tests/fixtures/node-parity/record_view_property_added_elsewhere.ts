// Code without the object's type gives it `b` at another type; so does a second view.
interface Bare { a: number }
interface Text { a: number; b?: string }
interface Count { a: number; b?: number }
function text(s: Bare): string { const t: Text = s; return typeof t.b; }
function count(s: Bare): string { const t: Count = s; return typeof t.b; }
function isText(s: Bare): boolean { const t: Text = s; return typeof t.b === "string"; }
const one: Bare = { a: 1 };
const loose: any = one;
loose.b = 5;
console.log(isText(one), loose.b);
export {};
