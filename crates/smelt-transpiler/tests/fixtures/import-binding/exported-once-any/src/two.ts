import { asAny, asUnknown, literal, viaMethod, constructed, iife, chosen, Made } from "./kinds.ts";
export function readTwo(): string {
  const unknownN = (asUnknown as { n: number }).n;
  return [asAny.n, unknownN, literal.n, viaMethod.n, constructed.n, iife.n, chosen.n].join(" ");
}
export function twoValues(): object[] {
  return [asAny, asUnknown as object, literal, viaMethod, iife, chosen];
}
export function twoMade(): Made {
  return constructed;
}
