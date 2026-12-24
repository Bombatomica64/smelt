// A property an object literal computes prints as `[Getter]` and is not run.
export {};
interface HasNext { readonly next: number; label?: string | null; }
function make(): HasNext { let n = 0; return { get next(): number { n += 1; return n; } }; }
const a = make();
const plain: HasNext = { next: 7 };
const both: HasNext = { get next(): number { return 1; }, get label(): string | null { return null; } };
const none: HasNext = { next: 3, label: null };
const text: HasNext = { next: 4, label: "x" };
console.log(a, a.next, a.next);
console.log(plain, both, none, text);
console.log([plain, a]);
interface Lists { readonly xs: number[]; }
const l1: Lists = { get xs(): number[] { return [1]; } };
const l2: Lists = { xs: [1, 2] };
console.log(l1, l2);
