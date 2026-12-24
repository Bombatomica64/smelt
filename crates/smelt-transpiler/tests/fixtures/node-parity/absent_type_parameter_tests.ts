// `T | null` and `T | undefined` whose `T` is absent itself, asked in every way.
type N = number | null; type U = number | undefined;
function nIsU<T>(x: T | null): boolean { return x === undefined; }
function nIsN<T>(x: T | null): boolean { return x === null; }
function nNotU<T>(x: T | null): boolean { return x !== undefined; }
function uIsN<T>(x: T | undefined): boolean { return x === null; }
function uIsU<T>(x: T | undefined): boolean { return x === undefined; }
function nKind<T>(x: T | null): string { return typeof x; }
function uKind<T>(x: T | undefined): string { return typeof x; }
function nObj<T>(x: T | null): boolean { return typeof x === "object"; }
function nUnd<T>(x: T | null): boolean { return typeof x === "undefined"; }
function nText<T>(x: T | null): string { return `${x}|${String(x)}`; }
function uText<T>(x: T | undefined): string { return `${x}|` + x; }
console.log(nIsU<U>(undefined), nIsU<U>(null), nIsU<U>(1), nIsU<number>(null), nIsU<N>(null));
console.log(nIsN<U>(undefined), nIsN<U>(null), nIsN<U>(1), nIsN<number>(null), nIsN<N>(null));
console.log(nNotU<U>(undefined), nNotU<U>(null), nNotU<U>(1));
console.log(uIsN<N>(undefined), uIsN<N>(null), uIsN<N>(1), uIsN<number>(undefined));
console.log(uIsU<N>(undefined), uIsU<N>(null), uIsU<N>(1), uIsU<number>(undefined));
console.log(nKind<U>(undefined), nKind<U>(null), nKind<U>(1), uKind<N>(null), uKind<N>(undefined), uKind<N>(2));
console.log(nObj<U>(undefined), nObj<U>(null), nUnd<U>(undefined), nUnd<U>(null));
console.log(nText<U>(undefined), nText<U>(null), nText<U>(1), uText<N>(null), uText<N>(undefined), uText<N>(1));
