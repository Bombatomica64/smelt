// Node does not read the `paths` of a `tsconfig.json`; this says them to it: each
// package has its own.
import { registerHooks } from "node:module";
registerHooks({
  resolve(specifier, context, next) {
    if (!specifier.startsWith("@/")) return next(specifier, context);
    const own = /^.*\/packages\/[^/]+\//.exec(context.parentURL);
    const root = own ? `${own[0]}src/` : new URL("./src/lib/", import.meta.url).href;
    return next(`${root}${specifier.slice(2)}.ts`, context);
  },
});
