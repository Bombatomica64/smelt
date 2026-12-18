// A namespace is an `undefined` `var` until its first block runs: a member
// read before throws a `TypeError`.
function early(): number { return Late.v; }
try { console.log(early()); } catch (e) { console.log(String(e)); }
namespace Late {
  console.log("body runs");
  export const v = 5;
  export function w(): number { return Late.v + 1; }
  console.log(w());
}
console.log(early());
namespace Late {
  export const u = 6;
}
console.log(early(), Late.u, Late.w());
