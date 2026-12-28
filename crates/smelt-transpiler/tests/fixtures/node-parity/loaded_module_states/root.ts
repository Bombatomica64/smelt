import "./d1.ts";
import { both } from "./both.ts";
import "./d3.ts";
import { log } from "./log.ts";
log("root " + both);
export const root = both;
setTimeout(() => log("timer of root"), 5);
Promise.resolve().then(() => log("floating of root"));
export const nested = () => import("./d4.ts");
