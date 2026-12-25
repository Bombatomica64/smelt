// The same default inside an assignment pattern.
interface Opt<T> { a?: T }
function assigned<T>(o: Opt<T>, d: T): T { let a: T; ({ a = d } = o); return a; }
type N = number | null;
console.log(assigned<N>({ a: null }, 5), assigned<N>({}, 5), assigned<N>({}, null));
