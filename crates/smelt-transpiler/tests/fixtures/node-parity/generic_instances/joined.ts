// A choice between two callables, one of which reads fewer arguments.
interface Coin { value: number }
const one = (): number => 1;
const twice = (n: number): number => n * 2;
function choose(first: boolean) {
  const picked = first ? one : twice;
  return [picked(4), picked.length, picked === one, picked === twice, picked.name].join();
}
function filled<T>(size: number, item: T | ((at: number) => T)): T[] {
  const make = typeof item === "function" ? (item as (at: number) => T) : () => item;
  const out: T[] = [];
  for (let at = 0; at < size; at++) out.push(make(at));
  return out;
}
const relabel = <A, B>(row: A): B => row as unknown as B;
const same: Coin = { value: 4 };
const coins = filled(2, same);
coins[0].value = 9;
console.log(choose(true), choose(false));
console.log(same.value, coins.length, filled(3, (at) => at * at).join(), filled(2, "x").join());
console.log(relabel<Coin, { value: number }>(same).value);
