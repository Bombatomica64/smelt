// Records kept behind `unknown` and in unions are the same object at each read.
interface Row { a: number }
function same(left: unknown, right: unknown): boolean {
  return left === right;
}
function loose(left: any, right: any): boolean {
  return left == right;
}
function run(): void {
  const mixed: (Row | number)[] = [{ a: 0 }, 1];
  const first: unknown = mixed[0];
  const again: unknown = mixed[0];
  console.log(first === again, same(mixed[0], mixed[0]), loose(mixed[0], first), first === mixed[1]);
  const held: unknown[] = [{ a: 0 }, 1];
  const back = held as (Row | number)[];
  for (const i in back) {
    console.log(held[i as any] == back[i as any]);
  }
}
run();
