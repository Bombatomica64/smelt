import { runKinds } from "./kind-main.ts";
import copied, { copyVar, copyLet, copyMoving, letCopy, varCopy, pairA, pairB, named } from "./copies.ts";
import { viaCycle } from "./cycle.ts";
import { move } from "./vars.ts";

move(9);
console.log(copyVar, copyLet, copyMoving, letCopy, varCopy, pairA, pairB, named, copied, viaCycle);
function show(): string {
  return [copyVar, copyLet, copyMoving, letCopy, varCopy, pairA, pairB, named, copied, viaCycle].join(" ");
}
console.log(show());
runKinds();
