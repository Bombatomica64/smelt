import { K2, K3, make } from "./re.ts";
import { A, C, touched } from "./shapes.ts";
import copied, { bump, count, snapshot } from "./counter.ts";
import live from "./live.ts";
import seven from "./function-default.ts";

console.log(new K2().v + K2.n, new K3().v + K3.n, make(), new K2() instanceof K3, K2.m);
console.log(touched, A.who(), new C().who());
bump();
console.log(copied, snapshot, count, live);
console.log(seven());
