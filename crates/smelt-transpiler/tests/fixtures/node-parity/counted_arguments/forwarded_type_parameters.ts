function counted(a: number, b?: string): string {
  return `${a}/${b}/${arguments.length}`;
}
function plain(a: number, b?: string): string {
  return `${a}/${b}`;
}
function wrap<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return (...args) => f(...args);
}
function count<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => [number, R] {
  return (...args) => [args.length, f(...args)];
}
function outer<B extends unknown[], R>(g: (...b: B) => R): (...b: B) => [number, R] {
  return count(g);
}
const twice = wrap(wrap(counted));
console.log(twice(1), twice(1, undefined), twice(1, "b"));
const c = count(plain);
console.log(c(1), c(1, undefined), c(1, "z"));
const n = count(wrap(plain));
console.log(n(1), n(1, undefined));
const o = outer(plain);
console.log(o(2), o(2, undefined), o(2, "y"));
class Hub<Args extends unknown[]> {
  private handlers: ((...args: Args) => void)[] = [];
  private seen = 0;
  on(handler: (...args: Args) => void): void {
    this.handlers.push(handler);
  }
  emit(...args: Args): number {
    this.seen += args.length;
    for (const h of this.handlers) h(...args);
    return this.seen;
  }
}
const hub = new Hub<[a: number, b?: string]>();
hub.on((a, b) => {
  console.log("h", a, b);
});
console.log(hub.emit(1), hub.emit(2, undefined), hub.emit(3, "q"));
function later<A extends any[]>(
  f: (...args: A) => void,
): { call: (...args: A) => void; flush: () => void } {
  const queue: A[] = [];
  return {
    call: (...args: A) => {
      queue.push(args);
    },
    flush: () => {
      for (const q of queue) {
        console.log(q.length);
        f(...q);
      }
    },
  };
}
const l = later((a: number, b?: string) => {
  console.log(a, b);
});
l.call(1);
l.call(2, undefined);
l.call(3, "w");
l.flush();
function after<A extends any[], R>(k: number, f: (...args: A) => R): (...args: A) => R | undefined {
  let times = 0;
  return (...args) => {
    times += 1;
    if (times >= k) {
      return f(...args);
    }
    return undefined;
  };
}
const af = after(2, plain);
console.log(af(1), af(2), af(3, "e"));
export {};
