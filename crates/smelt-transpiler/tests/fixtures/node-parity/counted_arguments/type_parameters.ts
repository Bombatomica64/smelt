type Emitter<Args extends any[]> = {
  readonly emit: (...args: Args) => void;
  readonly seen: () => number;
};
function emitter<Args extends any[]>(fn: (...args: Args) => string): Emitter<Args> {
  let count = 0;
  return {
    emit: (...args) => {
      count += args.length;
      console.log(fn(...args), args.length);
    },
    seen: () => count,
  };
}
const e = emitter((a: string, b: number) => `${a}:${b * 2}`);
e.emit("x", 3);
e.emit("y", 4);
console.log(e.seen());
const z = emitter(() => "none");
z.emit();
console.log(z.seen());
const o = emitter((a: number, b?: string) => `${a}/${b}`);
o.emit(1);
o.emit(2, "q");
o.emit(3, undefined);
console.log(o.seen());
function wrap<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return (...args) => {
    console.log("n", args.length);
    return f(...args);
  };
}
console.log(wrap((x: number, y: number) => x + y)(1, 2));
console.log(wrap((s: string, k: number = 2) => s.repeat(k))("ab"));
function apply<A extends unknown[], R>(f: (...args: A) => R, ...args: A): R {
  return f(...args);
}
console.log(
  apply((a: number, b: string) => a + b, 1, "k"),
  apply(() => 5),
);
type Red<Args extends any[] = [], R = never> = {
  reducer?: (acc: R | undefined, ...params: Args) => R;
  done: (r: R) => void;
};
function fold<Args extends any[] = [], R = never>({ reducer, done }: Red<Args, R>): Emitter<Args> {
  let acc: R | undefined;
  let n = 0;
  return {
    emit: (...args) => {
      n++;
      if (reducer) {
        acc = reducer(acc, ...args);
        done(acc);
      }
    },
    seen: () => n,
  };
}
const f = fold<[number, string], number>({
  reducer: (acc: number | undefined, x: number, w: string): number => (acc ?? 0) + x + w.length,
  done: (r: number) => console.log("acc", r),
});
f.emit(1, "ab");
f.emit(10, "");
console.log(f.seen());
export {};
