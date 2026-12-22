// An optional call through a function value typed `(...args: any[]) => any`.

type AnyFn = (...args: any[]) => any;
const log: string[] = [];
function side(tag: string): string {
  log.push(tag);
  return tag;
}
function pick(on: boolean): AnyFn | undefined {
  return on ? (a, b) => `${a}-${b}` : undefined;
}

// An absent callee answers undefined and evaluates no argument.
const off = pick(false);
const on = pick(true);
console.log(off?.(side("a"), 1), on?.(side("b"), 2), log.join(","));

// The same through a property, and with a list spread.
interface Holder {
  cb?: AnyFn;
}
const empty: Holder = {};
const full: Holder = { cb: (...all) => all.length };
const xs = [7, 8, 9];
console.log(empty.cb?.(side("c")), full.cb?.(...xs), full.cb?.(side("d")), log.join(","));

// The answer at a typed destination, and a callee that throws.
const text: string | undefined = on?.("x", "y");
console.log(text === undefined ? "none" : text.toUpperCase());
const failing: Holder = {
  cb: () => {
    throw new Error("boom");
  },
};
try {
  failing.cb?.();
} catch (error) {
  console.log(error instanceof Error ? error.message : "other");
}

// A typed optional callee keeps its typed call.
type Typed = (n: number) => number;
function typed(on: boolean): Typed | undefined {
  return on ? (n) => n * 2 : undefined;
}
const typedOn = typed(true);
const typedOff = typed(false);
console.log(typedOn?.(4), typedOff?.(4));

// Inside a `try`, present and absent, erased and typed, throwing and not.
interface Mixed {
  loose?: AnyFn;
  strict?: (n: number) => number;
}
function attempt(target: Mixed): string {
  try {
    const loose = target.loose?.("p", "q");
    const strict = target.strict?.(5);
    return `${loose} ${strict}`;
  } catch (error) {
    return error instanceof Error ? `caught ${error.message}` : "other";
  }
}
console.log(attempt({}));
console.log(attempt({ loose: (a, b) => a + b, strict: (n) => n + 1 }));
console.log(
  attempt({
    strict: (n) => {
      if (n > 1) throw new Error("strict");
      return n;
    },
  }),
);

// Inside a `try`: nothing answered, an answer that may be absent, an argument that runs code only when the callee is there.
interface Hooks {
  done?: (tag: string) => void;
  find?: (n: number) => string | undefined;
  code?: (n: number) => number;
}
function run(hooks: Hooks): string {
  try {
    hooks.done?.(side("e"));
    const found = hooks.find?.(3);
    const code = hooks.code?.(4);
    return `${found} ${code}`;
  } catch (error) {
    return error instanceof Error ? `caught ${error.message}` : "other";
  } finally {
    log.push("end");
  }
}
console.log(run({}));
console.log(
  run({
    done: (t) => {
      log.push(`done ${t}`);
    },
    find: (n) => (n > 2 ? undefined : "x"),
    code: (n) => n * 2,
  }),
);
console.log(run({ code: () => { throw new Error("code"); } }));
console.log(run({ done: () => { throw new Error("done"); } }));
console.log(log.join(","));
