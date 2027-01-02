import count, { bump } from "./counter.ts";
import total, { add } from "./copied.ts";
bump(); bump(); add();
console.log(count, total);
