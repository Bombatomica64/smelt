// A constraint that mixes collections and objects: each value answers its own.
interface Sized { size: number }
interface Long { length: number }
function long<T extends string | Long>(s: T): number { return s.length; }
function sized<T extends Map<string, number> | Sized>(s: T): number { return s.size; }
function open<T extends { length: number }>(s: T): number { return s.length; }
console.log(long("four"), long({ length: 9 }), long([1, 2, 3]));
console.log(sized(new Map([["a", 1], ["b", 2]])), sized({ size: 7 }), sized(new Set([1])));
console.log(open("five5"), open([1, 2]), open({ length: 8 }));
export {};
