import * as decoy from "./decoy.ts";
import { f, g, i } from "./chain.ts";
import * as chain from "./chain.ts";

console.log(f(), g(), i(), decoy.f(), decoy.g(), decoy.h());
console.log(chain.f(), chain.g(), Object.keys(chain).join());
