// A test finds a missing element in a variable only when the element was put in
// it before the test. A function whose tests all come first keeps its type
// parameter, and each way to come before is followed: around a loop, through a
// `catch`, a closure, a caller, a container that an earlier call filled.

async function foldLater<T, U>(
  items: readonly T[],
  step: (sum: U, item: T) => Promise<U>,
  start?: U,
): Promise<U> {
  let from = 0;
  if (start == null) {
    start = items[0] as unknown as U;
    from = 1;
  }
  let sum: U = start!;
  for (let i = from; i < items.length; i++) sum = await step(sum, items[i]!);
  return sum;
}

function copiedFirst<T>(items: T[], given: T | undefined): string {
  const before = given;
  const said = before === undefined ? "absent" : "there";
  given = items[items.length];
  return said + items.length;
}

function aroundALoop<T>(items: T[], given: T): string {
  let said = "";
  for (let turn = 0; turn < 2; turn++) {
    said += given === undefined ? "absent " : "there ";
    given = items[items.length] as T;
  }
  return said;
}

function copiedAroundALoop<T>(items: T[], given: T): string {
  let said = "";
  for (let turn = 0; turn < 2; turn++) {
    const now = given;
    said += now === undefined ? "absent " : "there ";
    given = items[items.length] as T;
  }
  return said;
}

function fails(yes: boolean): void {
  if (yes) throw new Error("failed");
}

function afterAThrow<T>(items: T[], given: T): string {
  try {
    given = items[items.length] as T;
    fails(items.length > 0);
    return "passed";
  } catch {
    return given === undefined ? "absent" : "there";
  }
}

function inAClosure<T>(items: T[], given: T): string {
  const say = (): string => (given === undefined ? "absent" : "there");
  const first = say();
  given = items[items.length] as T;
  return `${first} ${say()}`;
}

function byAClosure<T>(items: T[], given: T): string {
  const lose = (): void => {
    given = items[items.length] as T;
  };
  lose();
  return given === undefined ? "absent" : "there";
}

function calledInside<T>(items: T[]): string {
  const say = (given: T): string => {
    const said = given === undefined ? "absent" : "there";
    given = items[0] as T;
    return said;
  };
  return say(items[items.length] as T);
}

function asked<T>(items: T[], given: T): string {
  const said = given === undefined ? "absent" : "there";
  given = items[0] as T;
  return said;
}

function caller<T>(items: T[]): string {
  return asked(items, items[items.length] as T);
}

function byDefault<T>(items: T[], given: T = items[items.length] as T): string {
  return given === undefined ? "absent" : "there";
}

function throughAValue<T>(
  items: T[],
  ask: (items: T[], given: T) => string,
): string {
  return ask(items, items[items.length] as T);
}

function askingLater<T>(items: T[]): string {
  return throughAValue(items, asked);
}

function keptInABox<T>(box: { held: T }, items: T[]): string {
  const said = box.held === undefined ? "absent" : "there";
  box.held = items[items.length] as T;
  return said;
}

function asserted<T>(items: T[], given: T | undefined): string {
  const now = given as T;
  const said = now === undefined ? "absent" : "there";
  given = items[0];
  return said;
}

function inOneBlock<T>(items: T[], given: T): string {
  given = items[items.length] as T;
  return given === undefined ? "absent" : "there";
}

function toldFirst<T>(given: T | T[], items: T[]): string {
  const told = `<${given}>`;
  if (Array.isArray(given)) given.push(items[items.length] as T);
  return told;
}

const attempt =
  <A extends any[], R>(run: (...given: A) => R) =>
  async (...given: A): Promise<any> => {
    try {
      return [undefined, await run(...given)];
    } catch (failed) {
      return [failed, undefined];
    }
  };

// What is called later is given an error that may be absent, never an `R`.
async function withLater<R>(
  run: (add: (later: (failed?: any) => any) => void) => Promise<R>,
): Promise<R> {
  const all: ((failed?: any) => any)[] = [];
  const add = (later: (failed?: any) => any): number => all.push(later);
  const [failed, answer] = await attempt(run)(add);
  for (const later of all) await attempt(later)(failed);
  if (failed) throw failed;
  return answer;
}

async function main(): Promise<void> {
  const add = async (sum: number, item: number): Promise<number> => sum + item;
  console.log(await foldLater([1, 2, 3], add), await foldLater([1, 2], add, 10));
  console.log(copiedFirst([1], 2), copiedFirst<number>([1], undefined));
  console.log(aroundALoop([1], 2), copiedAroundALoop([1], 2));
  console.log(afterAThrow([1], 2), afterAThrow<number>([], 2));
  console.log(inAClosure([1], 2), byAClosure([1], 2), calledInside([1]));
  console.log(asked([1], 2), caller([1]), byDefault([1]), byDefault([1], 2));
  console.log(throughAValue([1], asked), askingLater([1]));
  const box = { held: 1 };
  console.log(keptInABox(box, [1]), keptInABox(box, [1]));
  console.log(asserted([1], 2), asserted<number>([1], undefined), inOneBlock([1], 2));
  const list = [1];
  console.log(toldFirst(list, [1]), toldFirst(list, [1]));
  const seen: string[] = [];
  const answer = await withLater(async (add) => {
    add((failed) => seen.push(failed === undefined ? "fine" : "failed"));
    return 7;
  });
  console.log(answer, seen.join());
}

void main();
