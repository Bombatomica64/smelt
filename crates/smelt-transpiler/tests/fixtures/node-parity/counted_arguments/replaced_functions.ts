// A function variable that another closure replaces by one that counts.
function run(): void {
  const plain = (a?: number): number => a ?? -1;
  const counts = (...given: (number | undefined)[]): number => given.length * 100;
  let held: (a?: number) => number = plain;
  const swap = (): void => {
    held = counts;
  };
  console.log(held(), held(1));
  swap();
  console.log(held(), held(undefined), held(1));
}
run();
let top: (a?: number) => number = (a) => a ?? -2;
console.log(top());
function swapTop(): void {
  top = (...given: (number | undefined)[]) => given.length * 10;
}
swapTop();
console.log(top(), top(undefined));
function names(): void {
  let act = function first(): number {
    return 1;
  };
  const read = (): string => act.name;
  console.log(act.name, read());
  const change = (): void => {
    act = function second(): number {
      return 2;
    };
  };
  change();
  console.log(act.name, read(), act.length);
}
names();
export {};
