// A call that answers `undefined` or `null` still runs where an optional is
// wanted.
type Maybe = number | undefined;

function noisy(tag: string): undefined {
  console.log("noisy", tag);
  return undefined;
}

function nothing(tag: string): null {
  console.log("nothing", tag);
  return null;
}

async function later(tag: string): Promise<undefined> {
  await Promise.resolve();
  console.log("later", tag);
  return undefined;
}

function returned(): Maybe {
  return noisy("returned");
}

function returnedNull(): string | null {
  return nothing("returned");
}

async function awaited(): Promise<Maybe> {
  return await later("awaited");
}

async function passedOn(): Promise<Maybe> {
  return later("passed on");
}

function takes(value: Maybe, other: string | null): void {
  console.log(value, other);
}

interface Closer {
  close(n: number): boolean | undefined;
  either(n: number): string | number | null;
  whole(n: number): unknown;
  later(n: number): Promise<boolean | undefined>;
}

class Port implements Closer {
  close(n: number): undefined {
    console.log("close", n);
    return undefined;
  }

  either(n: number): null {
    console.log("either", n);
    return null;
  }

  whole(n: number): undefined {
    console.log("whole", n);
    return undefined;
  }

  async later(n: number): Promise<undefined> {
    console.log("later", n);
    return undefined;
  }
}

function shut(closer: Closer): void {
  console.log(closer.close(2), closer.either(3), closer.whole(4));
}

function calls(back: (n: number) => Maybe): void {
  console.log(back(3));
}

function identity<T>(value: T): T {
  return value;
}

const held: Maybe = noisy("held");
console.log(held, returned(), returnedNull());
takes(noisy("first"), nothing("second"));
shut(new Port());
calls((n) => noisy(`arrow ${n}`));
const record: { a: Maybe; b: string | null } = { a: noisy("field"), b: nothing("field") };
console.log(record.a, record.b);
const items: Maybe[] = [1, noisy("item"), 2];
console.log(items.length, items[1]);
const chosen: Maybe = items.length > 2 ? noisy("chosen") : 1;
console.log(chosen, identity<Maybe>(noisy("generic")));
let stored: Maybe = 1;
stored = noisy("stored");
console.log(stored, noisy("left") ?? "fallback");

async function shutLater(closer: Closer): Promise<void> {
  console.log(await closer.later(5));
}

async function fails(): Promise<undefined> {
  await Promise.resolve();
  throw new Error("lost");
}

// The answer of `fails` is waited for, so its rejection is this one's.
async function through(): Promise<Maybe> {
  return fails();
}

async function main(): Promise<void> {
  try {
    await through();
    console.log("not reached");
  } catch (error) {
    console.log("caught", (error as Error).message);
  }
  await shutLater(new Port());
  console.log(await awaited(), await passedOn());
  takes(await later("argument"), null);
  const kept: Maybe = await later("kept");
  console.log(kept);
}

main();
