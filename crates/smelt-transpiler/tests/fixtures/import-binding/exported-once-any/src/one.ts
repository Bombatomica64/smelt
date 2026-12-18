import { asAny, asUnknown, literal, viaMethod, constructed, iife, chosen, Made } from "./kinds.ts";
export function readOne(): string {
  const unknownN = (asUnknown as { n: number }).n;
  return [asAny.n, unknownN, literal.n, viaMethod.n, constructed.n, iife.n, chosen.n].join(" ");
}
export function oneValues(): object[] {
  return [asAny, asUnknown as object, literal, viaMethod, iife, chosen];
}
export function oneMade(): Made {
  return constructed;
}
