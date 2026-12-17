// A boolean callback takes the boolean overload of an overloaded function
// re-exported through a barrel, as TypeScript resolves it: the type-predicate
// overload would erase the first list.
import { partition } from "./index.ts";

interface Account {
  id: string;
  orders: number;
  active: boolean;
}

const accounts: Account[] = [
  { id: "a", orders: 2, active: true },
  { id: "b", orders: 0, active: false },
  { id: "c", orders: 5, active: true },
];

function splitActive(list: Account[]): [Account[], Account[]] {
  return partition(list, account => account.orders > 0);
}

const [active, idle] = splitActive(accounts);
const [on, off] = partition(accounts, account => account.active);
const [numbers, rest] = partition([1, "x", 2] as (number | string)[], (v): v is number => typeof v === "number");
console.log(active.map(a => a.id).join(","), idle.map(a => a.id).join(","));
console.log(on.length, off.length, on[0].orders + off[0].orders);
console.log(numbers.reduce((s, n) => s + n, 0), rest.join(""));
