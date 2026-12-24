import { silent } from "./silent.ts";
console.log("before", silent());
if (silent() === 2) {
  throw new Error("module failed");
}
console.log("never printed");
