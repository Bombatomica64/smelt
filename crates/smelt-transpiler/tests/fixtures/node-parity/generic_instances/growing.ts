function nest<T>(value: T, depth: number): number { return depth === 0 ? 0 : 1 + nest<[T]>([value], depth - 1); }
function swap<A, B>(a: A, b: B, n: number): string { return n === 0 ? `${a}|${b}` : swap<B, A>(b, a, n - 1); }
console.log(nest(5, 3), nest("a", 2), swap(1, "x", 3));
