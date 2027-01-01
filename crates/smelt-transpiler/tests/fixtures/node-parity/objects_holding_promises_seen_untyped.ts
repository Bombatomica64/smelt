// An object that holds a promise or a generator keeps it when it is seen without its type.
class Box { wait = Promise.resolve(1); none: Promise<void> = Promise.resolve(); run = steps(); }
function* steps(): Generator<number, string> { yield 1; return "end"; }
const boxes: unknown[] = [new Box()];
const first = boxes[0] as Box;
const erased = { b: [new Box()] } as unknown as { b: { wait: Promise<number>; run: Generator<number, string>; none: Promise<void> }[] };
console.log(boxes, [new Box()]);
async function main() {
  console.log(await first.wait, await first.none, first.run.next(), first.run.next());
  const seen = erased.b[0]; console.log(await seen.wait, await seen.none, [...seen.run]);
  const list: unknown = [new Box()]; for (const item of list as { wait: unknown }[]) console.log(await item.wait, typeof item.wait, item.wait instanceof Promise);
  console.log(JSON.stringify([new Box()]));
}
main();
