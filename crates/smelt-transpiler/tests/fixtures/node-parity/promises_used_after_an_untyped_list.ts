// A promise and a generator are awaited and stepped after their object was an item of `unknown[]`.
class Job { wait = Promise.resolve(7); run = steps("class"); }
interface Task { wait: Promise<number>; run: Generator<string, number>; }
function* steps(name: string): Generator<string, number> { yield name; yield name + " again"; return 3; }
function seen(items: unknown[]): { wait: Promise<number>; run: Generator<string, number> }[] { return items as { wait: Promise<number>; run: Generator<string, number> }[]; }
function keep<T>(item: T): unknown { const all: unknown[] = [item]; return all[0]; }
async function use(label: string, item: { wait: unknown; run: unknown }): Promise<void> {
  const value = await item.wait; const run = item.run as Generator<string, number>;
  console.log(label, value, run.next().value, [...run]);
}
async function main(): Promise<void> {
  const jobs: Job[] = [new Job()]; const tasks: Task[] = [{ wait: Promise.resolve(8), run: steps("task") }];
  const fromJobs: unknown[] = jobs; const fromTasks: unknown[] = tasks;
  await use("job", fromJobs[0] as { wait: unknown; run: unknown });
  await use("task", fromTasks[0] as { wait: unknown; run: unknown });
  const more: unknown[] = [[new Job()], new Map([["k", new Job()]]), { in: new Job() }];
  await use("nested", (more[0] as { wait: unknown; run: unknown }[])[0]!);
  await use("map", (more[1] as Map<string, { wait: unknown; run: unknown }>).get("k")!);
  await use("field", (more[2] as { in: { wait: unknown; run: unknown } }).in);
  const [one] = seen([new Job()]); console.log("typed", await one!.wait, one!.run.next().value);
  await use("generic", keep(new Job()) as { wait: unknown; run: unknown });
}
main();
