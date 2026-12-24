// `===` compares numbers as numbers: `NaN` equals nothing, also under an optional.
interface Reading { value?: number; limit: number | null; error?: undefined; gone: null; both?: number | null }
function same(a: number | undefined, b: number | undefined): boolean { return a === b; }
function differ(a: number | null, b: number | null): boolean { return a !== b; }
function loose(a: number | null | undefined, b: number | null | undefined): boolean { return a == b; }
function mixed(a: number | undefined, b: number): boolean { return a === b; }
function self(r: Reading): string { return [r.value === r.value, r.limit === r.limit, r.both === r.both, r.both !== r.both].join(); }
function id(a: number | undefined): boolean { return a === a; }
console.log(same(NaN, NaN), same(1, 1), same(undefined, undefined), same(1, undefined), same(0, -0), id(NaN), id(2));
console.log(differ(NaN, NaN), differ(1, 1), differ(null, null), differ(null, 0));
console.log(loose(NaN, NaN), loose(null, undefined), loose(null, null), loose(3, 3), loose(0, null));
console.log(mixed(NaN, NaN), mixed(1, 1), mixed(undefined, NaN));
console.log(self({ value: NaN, limit: NaN, gone: null, both: NaN }), self({ limit: null, gone: null }));
const text = (a: string | undefined, b: string | undefined): boolean => a === b;
console.log(text("a", "a"), text(undefined, undefined), text("a", undefined));
// `null` and `undefined` are one value to `==` and two to `===`.
function apart(a: number | undefined, b: number | null): string { return [a === b, a !== b, a == b, a != b].join(); }
function either(a: string | null | undefined, b: string | null): string { return [a === b, a == b].join(); }
function against(a: number | null | undefined, b: number): string { return [a === b, a == b, a != b].join(); }
console.log(apart(undefined, null), apart(1, 1), apart(NaN, NaN), apart(undefined, 1));
console.log(either(undefined, null), either(null, null), either("a", "a"), either("a", null));
console.log(against(undefined, 1), against(null, 0), against(2, 2), against(NaN, NaN));
const list: (number | undefined)[] = [NaN, 1, undefined];
console.log(list.map((item, index) => item === list[index]).join(), list.indexOf(NaN), list.includes(NaN));
const total: number | string | undefined = Math.random() < 2 ? NaN : "n";
console.log(total === total);
// `??` on a property that is only absent answers the fallback.
function count(r: Reading): number { return r.error ?? 3; }
function none(r: Reading): string { return r.gone ?? "none"; }
function kept(r: Reading): number { return r.value ?? r.error ?? r.gone ?? 4; }
const plain: undefined = undefined;
console.log(count({ limit: 1, gone: null }), none({ limit: 1, gone: null }), kept({ limit: 1, gone: null }), plain ?? 5);
export {};
