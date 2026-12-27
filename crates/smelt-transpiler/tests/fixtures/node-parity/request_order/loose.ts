import { halted, kept, limited, repeated } from "./depot.ts";
import { firstStep, twoOf } from "./relay.ts";
export function looseUses(): string {
  const wild: any = JSON.parse('{"id":7,"tags":["x"]}');
  twoOf(wild)[0].id = 8;
  return [wild.id, limited(1)(wild).next[0] === wild, halted().next.length, repeated(2, wild.tags).length, firstStep(wild).next[0].id, kept(wild) === wild].join();
}
