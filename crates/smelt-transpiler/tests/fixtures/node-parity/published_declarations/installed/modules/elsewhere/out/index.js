import { twice } from "./lib/math.js";
export function scaled(box, by) {
  return { size: twice(box.size) * by };
}
export { twice };
// The mark says that the call does nothing. It does, and Node runs it.
export const started = /* @__PURE__ */ start();
function start() {
  globalThis.elsewhereStarted = "started";
}
