// A list of callbacks is all that names the parameter, in either order of the arguments.
interface Parcel { id: number; to: string }
function passes<T>(value: T, tests: ReadonlyArray<(value: T) => boolean>): boolean;
function passes<T>(tests: ReadonlyArray<(value: T) => boolean>): (value: T) => boolean;
function passes(...args: readonly any[]): unknown {
  if (args.length === 2) return all(args[0], args[1]);
  return (value: any) => all(value, args[0]);
}
function all<T>(value: T, tests: ReadonlyArray<(value: T) => boolean>): boolean { return tests.every((test) => test(value)); }
const parcel: Parcel = { id: 3, to: "Rome" };
const isRoman = (p: Parcel): boolean => { p.id += 1; return p.to === "Rome"; };
console.log(passes(parcel, [isRoman, (p) => p.id > 3]), passes([isRoman])(parcel), parcel.id, passes(4, []));
console.log(passes([(n: number) => n > 1, (n: number) => n < 3])(2), ["a", "bb"].filter(passes([(s: string) => s.length > 1])));
