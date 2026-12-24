// A destructuring default is taken for `undefined` only: `null` is kept.
interface Opt<T> { a?: T }
function prop<T>(o: Opt<T>): T { const { a = 7 as T } = o; return a; }
function item<T>(xs: T[], d: T): T { const [a = d] = xs; return a; }
function param<T>({ a = 7 as T }: Opt<T>): T { return a; }
function nested<T>(o: { in: Opt<T> }): T { const { in: { a = 9 as T } } = o; return a; }
type N = number | null;
console.log(prop<N>({ a: null }), prop<N>({}), prop<N>({ a: 1 }), prop<number>({}));
console.log(item<N>([null], 2), item<N>([], 2), item<N>([3], 2), item<N | undefined>([undefined], 2));
console.log(param<N>({ a: null }), param<N>({}), param<number>({ a: 4 }));
console.log(nested<N>({ in: { a: null } }), nested<N>({ in: {} }));
const o: Opt<N> = { a: null }; const { a = 6 } = o; const [b = 6]: N[] = [null];
console.log(a, b);
