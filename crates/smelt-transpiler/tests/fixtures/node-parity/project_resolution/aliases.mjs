// Node does not read the `paths` of a `tsconfig.json`; this says them to it.
import { registerHooks } from "node:module";
const root = new URL("./src/lib/", import.meta.url).href;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "one") return next(`${root}one.ts`, context);
    if (!specifier.startsWith("@/")) return next(specifier, context);
    const path = specifier.slice(2).replace(/\.js$/, "");
    return next(`${root}${path}.ts`, context);
  },
});
