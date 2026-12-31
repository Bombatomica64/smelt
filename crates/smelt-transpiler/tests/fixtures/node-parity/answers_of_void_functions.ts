// A function type that answers `void` takes a function that answers anything, and a
// call gives what that function returned.
const two: () => void = () => 2;
console.log(two());
const kept = two();
console.log(kept, String(two()), typeof two(), `${two()}`);

const text: () => void = () => "x";
for (const run of [() => two(), () => text()]) console.log(run());

function nothing(): void {}
function three(): number {
  return 3;
}
for (const run of [() => nothing(), () => three()]) console.log(run());
console.log([() => three(), () => nothing()].map((run) => run()));

interface Job {
  run: () => void;
  stop(): void;
}
const job: Job = {
  run: () => "ran",
  stop() {
    return [1];
  },
};
console.log(job.run(), job.stop());

function call(run: () => void): void {
  console.log(run());
}
call(() => 5);
call(() => {});
const seen: number[] = [];
call(() => seen.push(1));
[1, 2].forEach((item) => seen.push(item));
console.log(seen, nothing());

function pass(): void {
  return two();
}
const passed = (): void => two();
class Runner {
  run(): void {
    return two();
  }
}
interface Callable {
  (): void;
}
const callable: Callable = () => "called";
console.log(pass(), passed(), new Runner().run(), callable());

const later: () => Promise<void> = async () => {};
later().then((value) => console.log(value));

// Handed on as itself, to a place that takes an answer.
const doubled: (n: number) => void = (n) => n * 2;
console.log([1, 2].map(doubled), [3].map((n) => doubled(n)));
const wide: (n: number) => unknown = doubled;
console.log(wide(4));
function twice<T>(run: () => T): T[] {
  return [run(), run()];
}
console.log(twice(() => doubled(5)));

// A method that an object or a class answers more with than its interface says.
interface Goer {
  run(): void;
}
class Real implements Goer {
  run() {
    return 8;
  }
}
const runners: Goer[] = [{ run: () => 7 }, new Real()];
console.log(runners.map((one) => one.run()));

async function awaited(): Promise<void> {
  const started: () => void = async () => 6;
  console.log(await started(), await Promise.resolve(7).then(doubled));
}
void awaited();
