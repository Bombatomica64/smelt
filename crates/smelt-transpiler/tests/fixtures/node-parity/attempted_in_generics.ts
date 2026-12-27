// A generic function that calls another one at a type of its own parameter.
const isThenable = (value: any): value is Promise<any> => !!value && !!value.then && typeof value.then === "function";
interface Tray { id: number; eggs: number }

async function guarded<R>(work: (note: (text: string) => void) => Promise<R>): Promise<R> {
  const notes: string[] = [];
  const [error, answer] = await attempted(work)((text) => { notes.push(text); });
  console.log(notes.join("+"), error === undefined);
  if (error) throw error;
  return answer as R;
}
async function again<Q>(times: number, work: (round: number) => Promise<Q>): Promise<Q | null> {
  for (let round = 1; round <= times; round++) {
    const [error, answer] = await attempted(work)(round);
    if (!error) return answer as Q;
    console.log("round", round, error.message);
  }
  return null;
}
function direct<T>(work: () => T): T | string {
  const [error, answer] = attempted(work)() as [Error, undefined] | [undefined, T];
  return error ? error.message : answer as T;
}
const attempted = <Args extends any[], Return>(work: (...args: Args) => Return) => {
  return (...args: Args): Return extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<Return>]> : [Error, undefined] | [undefined, Return] => {
    try {
      const made = work(...args);
      if (isThenable(made)) {
        return made.then((value) => [undefined, value]).catch((error) => [error, undefined]) as Return extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<Return>]> : [Error, undefined] | [undefined, Return];
      }
      return [undefined, made] as Return extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<Return>]> : [Error, undefined] | [undefined, Return];
    } catch (error) {
      return [error as any, undefined] as Return extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<Return>]> : [Error, undefined] | [undefined, Return];
    }
  };
};
async function main(): Promise<void> {
  const tray: Tray = { id: 1, eggs: 6 };
  const same = await guarded(async (note) => { note("a"); note("b"); return tray; });
  same.eggs = 12;
  console.log(tray.eggs, same === tray);
  console.log(await guarded(async () => "text"));
  try { await guarded(async (note) => { note("c"); throw new Error("lost"); }); } catch (error) { console.log((error as Error).message); }
  console.log(await again(3, async (round) => { if (round < 3) throw new Error("r" + round); return round * 2; }));
  console.log(await again(1, async (): Promise<Tray> => { throw new Error("none"); }));
  console.log(direct(() => 5), direct((): number => { throw new Error("sync"); }));
}
main();
