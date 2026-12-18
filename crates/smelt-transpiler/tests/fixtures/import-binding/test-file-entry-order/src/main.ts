import { register, log } from "./reg.ts";
import { helper } from "./other.ts";
register("main");
export function total(): string {
  return log() + helper();
}
