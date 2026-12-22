type Tuple = [[Function, unknown], Record<string, string>];

function compose(middleware: [[Function, unknown], unknown][] | [[Function]][]): () => number {
  return () => middleware.length;
}
function fill(xs: [[Function, unknown], unknown][] | [[Function]][]): void {
  (xs as unknown[]).pop();
}

const list: Tuple[] = [];
const run = compose(list);
list.push([[() => 1, undefined], {}]);
list.push([[() => 2, undefined], {}]);
console.log(run());
fill(list);
console.log(list.length, run());

function addUnknown(xs: unknown[]): void { xs.push(new Error("added")); }
function pushT<T>(xs: T[], x: T): number { return xs.push(x); }
const errors: Error[] = [new Error("a")];
addUnknown(errors);
console.log(errors.length, errors[1].message);
const erased: unknown = errors;
(erased as unknown[]).push(new Error("c"));
console.log(errors.length, errors[2].message);
console.log(pushT(errors, new Error("d")), errors.length);
const fns: Function[] = [() => 1];
addUnknown(fns as unknown[]);
console.log(fns.length);
const pairs: [string, Error][] = [["a", new Error("x")]];
(pairs as unknown[]).push(["b", new Error("y")]);
console.log(pairs.length, pairs[1][1].message);
