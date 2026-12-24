// `??` on a value whose type is a type parameter that can be absent.
function headOr<T>(xs: T[], d: T): T { return xs[0] ?? d; }
console.log(headOr<number | undefined>([undefined], 7), headOr<number | null>([null], 7), headOr([1], 7), headOr<number>([], 7));
function orFallback<T>(a: T, b: T): T { return a ?? b; }
console.log(orFallback<number | undefined>(undefined, 3), orFallback<string | null>(null, "x"), orFallback<number | null>(0, 3), orFallback(5, 6));
function firstNull<T>(xs: T[]): boolean { return xs[0] === null; }
function firstUndef<T>(xs: T[]): boolean { return xs[0] === undefined; }
console.log(firstNull<number | null>([null]), firstNull<number | null>([]), firstUndef<number | null>([null]), firstUndef<number | null>([]));
function opt2<T>(a: T | undefined, b: T): T { return a ?? b; }
console.log(opt2<number | null>(null, 4), opt2<number | null>(undefined, 4), opt2<number | null>(3, 4), opt2<number>(undefined, 4));
function optOr<T>(a: T | undefined, b: T): T { return a || b; }
console.log(optOr<number | null>(null, 4), optOr<number | null>(undefined, 4), optOr<number>(0, 4), optOr<string>("", "d"));
