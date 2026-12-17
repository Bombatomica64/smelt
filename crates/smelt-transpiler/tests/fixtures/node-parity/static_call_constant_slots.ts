// A call specialized on its arguments may read a module constant. It may not
// read a module binding that something reassigns, or whose initializer runs
// other code.
type Fn = (...args: any) => unknown;
type Check = (x: number) => boolean;

function purry(fn: Fn, args: readonly unknown[]): unknown {
  const diff = fn.length - args.length;
  if (diff === 0) return fn(...args);
  if (diff === 1) return (data: unknown) => fn(data, ...args);
  throw new Error("Wrong number of arguments");
}

function anyPass<T>(data: T, fns: readonly ((data: T) => boolean)[]): boolean;
function anyPass<T>(fns: readonly ((data: T) => boolean)[]): (data: T) => boolean;
function anyPass(...args: readonly unknown[]): unknown {
  return purry(anyPassImplementation, args);
}
const anyPassImplementation = <T>(data: T, fns: readonly ((data: T) => boolean)[]): boolean =>
  fns.some((fn) => fn(data));

const constant: Check[] = [(x) => x === 3, (x) => x === 4];
const pushed: Check[] = [(x) => x === 3];
let assigned: Check[] = [(x) => x === 3];
let destructured: Check[] = [(x) => x === 3];

function make(): Check[] {
  console.log("made");
  return [(x) => x === 3];
}
const computed: Check[] = make();

function readConstant(): string {
  return `${anyPass(4, constant)} ${anyPass(5, constant)}`;
}
function readPushed(): string {
  return `${anyPass(3, pushed)} ${anyPass(4, pushed)}`;
}
function readAssigned(): string {
  return `${anyPass(3, assigned)} ${anyPass(4, assigned)}`;
}
function readDestructured(): string {
  return `${anyPass(3, destructured)} ${anyPass(4, destructured)}`;
}
function readComputed(): string {
  return `${anyPass(3, computed)} ${anyPass(4, computed)}`;
}
function report(): void {
  console.log(readConstant(), readPushed(), readAssigned(), readDestructured(), readComputed());
}

report();
pushed.push((x) => x === 4);
assigned = [(x) => x === 4];
const store = (next: Check[]): void => {
  [0].forEach(() => {
    [destructured] = [next];
  });
};
store([(x) => x === 4]);
report();
console.log(anyPass(constant)(4), anyPass(pushed)(4), anyPass(assigned)(3), anyPass(destructured)(3));
