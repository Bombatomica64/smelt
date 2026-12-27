import v from "./obj.cts";
import u from "./use.cts";
import * as keys from "./keys.ts";
import Box from "./cl.cts";
console.log(v.f(), u === v, new Box(5).twice());
console.log(Object.keys(keys).join());
