interface Sender<A extends unknown[]> { send: (...args: A) => string }
function sender<A extends unknown[]>(f: (...args: A) => string): Sender<A> { return { send: (...args) => f(...args) }; }
type Pair<A extends any[]> = { first: Sender<A>; both(...args: A): string };
function pair<A extends any[]>(f: (...args: A) => string): Pair<A> { const first = sender(f); return { first, both: (...args) => f(...args) + first.send(...args) }; }
const pr = pair((n: number) => String(n * 2));
console.log(pr.both(4), pr.first.send(5));
export {};
