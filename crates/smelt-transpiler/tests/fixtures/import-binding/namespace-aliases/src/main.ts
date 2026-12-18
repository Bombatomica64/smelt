import { A } from "./m.ts";
import { NS, Uses, copies } from "./local.ts";
// An alias of an imported namespace reads it, in values and in types.
import X = A.B;

const t: X.T = { n: X.twice(X.v) };
const o = { X };
console.log(copies(), Uses.n, new NS.Alias().v);
console.log(X.v, t.n, o.X.v);
// The same alias inside a namespace block is that block's own name.
namespace Inside {
  import D = A.B;
  export const got: D.T = { n: D.twice(D.v) + 1 };
}
console.log(Inside.got.n);
