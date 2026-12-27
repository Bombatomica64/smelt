// An arm that is a number beside one of a type parameter: `c ? value : 0` is a
// `T | number`, and the number is no `T`.
function orZero<T>(value: T, use: boolean): T | number { return use ? value : 0; }
function zeroOr<T>(value: T, use: boolean): T | number { return use ? 0 : value; }
function clamp<T extends number>(value: T, use: boolean): number { return use ? value : 0; }
function asT<T>(value: T, use: boolean): T { return (use ? value : 7) as T; }
function local<T>(value: T | undefined): string { const v = value === undefined ? 0 : value; return String(v); }
console.log(orZero("a", true), orZero("a", false), zeroOr("b", true), zeroOr("b", false), clamp(3, true), clamp(3, false));
console.log(asT(1, false), local("x"), local(undefined), local<number>(4));
