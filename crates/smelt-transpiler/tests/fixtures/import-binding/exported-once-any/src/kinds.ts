// Each exported binding below is made by code that counts its calls. Every
// reader, this module's function and the importers, reads the one value the
// declaration made.
let calls = 0;
function count(): number {
  calls++;
  return calls;
}
function anyValue(): any {
  return { n: count() };
}
function unknownValue(): unknown {
  return { n: count() };
}
const maker = {
  make(): { n: number } {
    return { n: count() };
  },
};
export class Made {
  n: number;
  constructor() {
    this.n = count();
  }
}
export const asAny = anyValue();
export let asUnknown = unknownValue();
export const literal = { n: count() };
export var viaMethod = maker.make();
export const constructed = new Made();
export const iife = (() => ({ n: count() }))();
export const chosen = calls > 0 ? { n: count() } : { n: -1 };
console.log("declared", calls);
export function readHere(): string {
  const unknownN = (asUnknown as { n: number }).n;
  return [asAny.n, unknownN, literal.n, viaMethod.n, constructed.n, iife.n, chosen.n].join(" ");
}
export function callCount(): number {
  return calls;
}
