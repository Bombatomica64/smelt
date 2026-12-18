// Each export copies the value an imported `let` or `var` holds when the
// declaration runs; a later write to the original does not reach the copy.
import { fixedVar, fixedLet, moving } from "./vars.ts";
export const copyVar = fixedVar;
export const copyLet = fixedLet;
export const copyMoving = moving;
export let letCopy = fixedVar;
export var varCopy = fixedLet;
export const pairA = fixedVar, pairB = moving;
const named = fixedLet;
export { named };
export default moving;
