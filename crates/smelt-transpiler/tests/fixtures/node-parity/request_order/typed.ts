import { halted, kept, limited, repeated } from "./depot.ts";
import { firstStep, twoOf } from "./relay.ts";
interface Parcel { id: number; weight: number }
interface Ticket { code: string; seat: number }
type Goods = Parcel;
export function typedUses(): string {
  const parcel: Parcel = { id: 1, weight: 2 };
  const goods: Goods = { id: 3, weight: 4 };
  twoOf(parcel)[1].weight = 9;
  const steps = [limited<Parcel>(2)(parcel).ends, limited<Goods>(1)(goods).ends, halted<Ticket>().next.length];
  const squares = repeated(3, (at) => at * at);
  return [parcel.weight, ...steps, squares.join("+"), firstStep(goods).next[0] === goods, firstStep("a").next[0].toUpperCase(), kept(goods).id].join();
}
