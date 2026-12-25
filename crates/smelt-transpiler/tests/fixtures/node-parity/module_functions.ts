// Functions held by the bindings of a module, one file per form.
import "./writes.ts";
import "./unions.ts";
import "./cycles.ts";
import "./expressions.ts";
import "./ahead.ts";
import "./early.ts";
import "./constants.ts";
import "./forms.ts";
import "./held.ts";
import "./made.ts";
import "./taken.ts";
import "./later.ts";
import "./bindings.ts";
import "./inferred.ts";
import "./wrapped.ts";
import "./receivers.ts";
import { later } from "./self_named.ts";
import "./blocks.ts";
import { serve } from "./ping.ts";
console.log(serve(3), serve(4));
// Arrows called above their declaration: exported, inferred, from a method, async.
const asyncA = async (n: number): Promise<number> => (n === 0 ? 0 : (await asyncB(n - 1)) + 1);
const asyncB = async (n: number): Promise<number> => (n === 0 ? 0 : (await asyncA(n - 1)) + 10);
asyncA(3).then((v) => console.log(v));
later(100).then((v) => console.log(v));
