import { log } from "./log.ts";
log("reject");
await Promise.resolve();
throw new TypeError("rejected late");
