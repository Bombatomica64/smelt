// The same for the union of a generic record's field, read in a generic function.
interface Slot<T> { many: (T | string)[] }
function at<U>(o: (U | string)[], i: number): U | string { return o[i]; }
function isThere<U>(o: (U | string)[], i: number): boolean { const f = o[i]; return f !== undefined; }
const s: Slot<number> = { many: [1, "a"] };
console.log(isThere(s.many, 1), isThere(s.many, 9), at(s.many, 9), at(s.many, 0));
export {};
