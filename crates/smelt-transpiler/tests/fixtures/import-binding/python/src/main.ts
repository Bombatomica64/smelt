import { pick } from "./a.py";
import { pick as other } from "./b.py";

export function both(): string {
  return pick(1) + other(2);
}
console.log(both());
