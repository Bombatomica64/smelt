// A function value whose signature and body mention its type parameters in a
// union, a promise and a function: both have one type for each.
type Left<L> = { kind: "left"; left: L };
type Right<R> = { kind: "right"; right: R };

function run(): Promise<void> {
  const turn = <L, R>(value: Left<L> | Right<R>): Left<R> | Right<L> =>
    value.kind === "left"
      ? { kind: "right", right: value.left }
      : { kind: "left", left: value.right };
  const once = turn<number, string>({ kind: "left", left: 4 });
  console.log(once.kind, once.kind === "right" ? once.right + 1 : once.left.length);
  const twice = turn(once);
  console.log(twice.kind, twice.kind === "left" ? twice.left * 2 : twice.right.length);

  const settle = <T>(value: T) => new Promise<T>((done) => done(value));
  const nest = <T>(outer: T) => <U>(inner: U): [U, T] => [inner, outer];
  const pair = nest("outer")(7);
  console.log(pair[0] + 1, pair[1].toUpperCase());

  function last<T>(items: T[]): T | undefined {
    return items.length === 0 ? undefined : items[items.length - 1];
  }
  console.log((last([1, 2, 3]) ?? 0) + 1, last<string>([]));

  return Promise.all([settle(20), settle("text")]).then(([count, text]) => {
    console.log(count + 1, text.length);
  });
}

// A constant at a generic signature, returned at one.
type Same = <T>(value: T) => T;
const sameValue: Same = (value) => value;
function same(): Same {
  return sameValue;
}
console.log(same()(3) + 1, same()("abc").length, same() === same());

run();
