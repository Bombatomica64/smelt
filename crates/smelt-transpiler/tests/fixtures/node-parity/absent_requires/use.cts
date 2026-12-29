function attempt(f: () => unknown): void {
  try { console.log("ok", f()); }
  catch (error) { const e = error as NodeJS.ErrnoException & { requireStack?: string[] }; console.log(e.name, e.code, e.message.split("\n")[0], e.requireStack?.length, e instanceof Error); }
}
attempt(() => require("./gone"));
attempt(() => require("no-such-package"));
attempt(() => require("no-such-package").thing);
attempt(() => require("node:nothing"));
let codec: { encode(s: string): string } = { encode: (s) => `<${s}>` };
try { codec = require("no-such-codec"); } catch { console.log("fallback"); }
console.log(codec.encode("a"));
try { const { encode } = require("no-such-codec"); console.log(encode("x")); } catch (e) { console.log((e as { code: string }).code); }
function own(require: (name: string) => number): number { return require("./gone"); }
console.log(own((name) => name.length));
