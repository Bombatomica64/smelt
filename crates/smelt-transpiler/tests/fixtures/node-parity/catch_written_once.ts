// A `catch` block is written once, however many calls, awaits and `throw`
// statements of the `try` body reach it. Each function here runs the success
// path and every failing path, and prints which one ran.

class AppError extends Error {
  readonly code: number;
  constructor(message: string, code: number) {
    super(message);
    this.code = code;
    this.name = "AppError";
  }
}

function step(name: string, fail: string): number {
  if (name === fail) {
    throw new AppError(`failed at ${name}`, name.length);
  }
  return name.length;
}

// Three calls, a handler that falls through, code after the `try`.
function fallsThrough(fail: string): string {
  let total = 0;
  let note = "none";
  try {
    const a = step("a", fail);
    total += a;
    const b = step("bb", fail);
    total += b * 10;
    total += step("ccc", fail) * 100;
  } catch (error) {
    note = error instanceof Error ? error.message : "unknown";
    console.log("fallsThrough handler", total);
  }
  return `${total} ${note}`;
}

// The handler returns; the code after the `try` is reached only normally.
function handlerReturns(fail: string): string {
  let total = 0;
  try {
    total += step("a", fail);
    total += step("bb", fail);
  } catch (error) {
    if (error instanceof AppError) {
      return `code ${error.code} after ${total}`;
    }
    return "other";
  }
  total *= 2;
  return `done ${total}`;
}

// The handler rethrows some errors and swallows the others.
function handlerRethrows(fail: string): number {
  let seen = 0;
  try {
    seen = step("a", fail);
    seen += step("bb", fail);
    seen += step("ccc", fail);
  } catch (error) {
    if (error instanceof AppError && error.code === 2) {
      throw new Error(`wrapped: ${error.message}`);
    }
    seen = -seen;
  }
  return seen;
}

// `throw` statements of the body enter the same handler as its calls.
function throwsDirectly(value: number, fail: string): string {
  try {
    if (value < 0) {
      throw new AppError("negative", value);
    }
    const left = step("left", fail);
    if (value > left) {
      throw new RangeError("too big");
    }
    return `ok ${step("right", fail) + left}`;
  } catch (error) {
    const text = error instanceof Error ? `${error.name}:${error.message}` : "?";
    return `caught ${text}`;
  }
}

// The result of a call in the body is read by the handler and after it.
function resultsEscape(fail: string): string {
  let first: number | undefined;
  let second: number | undefined;
  try {
    first = step("a", fail);
    second = step("bb", fail);
    if (first === second) {
      console.log("same");
    }
  } catch {
    console.log("escape handler", first, second);
  }
  return `${first}/${second}`;
}

// A `try` in a loop: `continue`, `break`, and a labelled jump, from the body
// and from the handler.
function inLoop(names: string[], fail: string): string {
  const log: string[] = [];
  outer: for (const name of names) {
    for (let round = 0; round < 3; round++) {
      try {
        if (round === 1 && name === "skip") {
          continue outer;
        }
        const size = step(name, fail);
        if (size === 4 && round === 0) {
          continue;
        }
        log.push(`${name}${round}=${step(`${name}${round}`, fail)}`);
        if (name === "last") {
          break outer;
        }
      } catch (error) {
        log.push(error instanceof Error ? error.message : "?");
        if (round === 1) {
          break;
        }
        continue;
      }
      log.push(".");
    }
    log.push("|");
  }
  return log.join(" ");
}

// The loop is inside the `try`.
function aroundLoop(names: string[], fail: string): string {
  let count = 0;
  let last = "";
  try {
    for (const name of names) {
      count += step(name, fail);
      if (count > 100) {
        break;
      }
      last = name;
      count += step(`${name}!`, fail);
    }
    count += step("end", fail);
  } catch (error) {
    last = error instanceof Error ? `${last}<${error.message}>` : last;
  }
  return `${count} ${last}`;
}

// A loop whose condition throws, retrying from the handler.
function retries(limit: number): string {
  let attempt = 0;
  while (true) {
    attempt += 1;
    try {
      const size = step(`try${attempt}`, attempt < limit ? `try${attempt}` : "");
      const more = step(`more${attempt}`, attempt === limit ? `more${attempt}` : "");
      return `attempt ${attempt} ${size} ${more}`;
    } catch (error) {
      if (attempt > limit) {
        return "gave up";
      }
      console.log("retry", attempt, error instanceof Error ? error.message : "?");
    }
  }
}

// Nested `try`s: the inner handler throws into the outer one.
function nested(fail: string, inner: string): string {
  const log: string[] = [];
  try {
    log.push(`o${step("outer", fail)}`);
    try {
      log.push(`i${step("inner", fail)}`);
      log.push(`j${step("join", fail)}`);
    } catch (error) {
      log.push(`inner(${error instanceof Error ? error.message : "?"})`);
      log.push(`r${step("rescue", inner)}`);
      log.push(`s${step("save", inner)}`);
    }
    log.push(`t${step("tail", fail)}`);
  } catch (error) {
    log.push(`outer(${error instanceof Error ? error.message : "?"})`);
  }
  log.push("after");
  return log.join(" ");
}

// `finally` runs on every way out.
function withFinally(fail: string, early: boolean): string {
  const log: string[] = [];
  const run = (): string => {
    try {
      log.push(`a${step("a", fail)}`);
      if (early) {
        return "early";
      }
      log.push(`b${step("bb", fail)}`);
      log.push(`c${step("ccc", fail)}`);
    } catch (error) {
      log.push("handler");
      if (fail === "ccc") {
        throw error;
      }
      return "handled";
    } finally {
      log.push("finally");
    }
    return "end";
  };
  try {
    const out = run();
    log.push(out);
    log.push(`z${step("zzzz", fail)}`);
  } catch (error) {
    log.push(error instanceof AppError ? `code${error.code}` : "?");
  }
  return log.join(" ");
}

// `finally` without `catch`.
function finallyOnly(fail: string): string {
  const log: string[] = [];
  try {
    try {
      log.push(`${step("a", fail)}`);
      log.push(`${step("bb", fail)}`);
    } finally {
      log.push("cleanup");
    }
    log.push("past");
  } catch {
    log.push("escaped");
  }
  return log.join(" ");
}

// A closure body.
function inClosure(names: string[], fail: string): string {
  return names
    .map((name) => {
      let kept = 0;
      try {
        kept = step(name, fail);
        const twice = step(`${name}${name}`, fail);
        return `${kept + twice}`;
      } catch (error) {
        kept = error instanceof AppError ? error.code : -1;
      }
      return `!${kept}`;
    })
    .join(",");
}

// A closure with a loop in it.
function closureLoop(fail: string): number {
  const sum = (names: string[]): number => {
    let total = 0;
    for (const name of names) {
      try {
        total += step(name, fail);
        if (total > 50) {
          break;
        }
        total += step(`${name}x`, fail);
      } catch {
        total += 1000;
        continue;
      }
      total += 1;
    }
    return total;
  };
  return sum(["p", "qq", "rrr"]);
}

async function later(name: string, fail: string): Promise<string> {
  await Promise.resolve();
  if (name === fail) {
    throw new AppError(`rejected ${name}`, 7);
  }
  return name.toUpperCase();
}

// Awaits and calls share one handler.
async function awaits(fail: string): Promise<string> {
  let text = "";
  try {
    text += await later("x", fail);
    const size = step("yy", fail);
    text += size;
    text += await later("zzz", fail);
  } catch (error) {
    text += error instanceof AppError ? `[${error.code}:${error.message}]` : "[?]";
  } finally {
    text += ".";
  }
  return text;
}

// A panic raised by a callback the runtime calls.
function viaCallback(values: number[], bad: number): string {
  try {
    const doubled = values.map((value) => {
      if (value === bad) {
        throw new TypeError(`bad ${value}`);
      }
      return value * 2;
    });
    const total = doubled.reduce((sum, value) => sum + value, 0);
    return `${total} ${step("w", bad === 99 ? "w" : "")}`;
  } catch (error) {
    return error instanceof Error ? `${error.name} ${error.message}` : "?";
  }
}

// Branches inside the body.
function branches(kind: string, fail: string): string {
  let out = "";
  try {
    if (kind === "one") {
      out += step("one", fail);
    } else if (kind === "two") {
      out += step("two!", fail);
    } else {
      switch (kind) {
        case "three":
          out += step("three", fail);
          break;
        case "four":
          throw new AppError("four", 4);
        default:
          out += "default";
      }
    }
    out += "+";
    out += step("tail", fail);
  } catch (error) {
    out += error instanceof AppError ? `<${error.code}>` : "<?>";
  }
  return out;
}

// One throwing call: its two failure channels (a thrown error and a Rust
// panic) share one arm of a plain `match`.
function single(fail: string): string {
  let total = 1;
  let length: number;
  try {
    length = step("only", fail);
    total += length;
  } catch (error) {
    total = -1;
    length = error instanceof AppError ? error.code * 100 : 0;
    console.log("single handler", error instanceof Error ? error.message : "?");
  }
  return `${total}/${length}`;
}

function singleInLoop(names: string[], fail: string): string {
  let out = "";
  for (const name of names) {
    try {
      out += step(name, fail);
    } catch {
      out += "!";
      if (name.length > 2) {
        break;
      }
      continue;
    }
    out += ",";
  }
  return out;
}

function singleInClosure(names: string[], fail: string): string {
  return names
    .map((name) => {
      try {
        return `${step(name, fail)}`;
      } catch (error) {
        return error instanceof Error ? `<${error.message}>` : "?";
      }
    })
    .join(" ");
}

function singlePanics(text: string): string {
  let shown = "";
  try {
    shown = decodeURIComponent(text);
  } catch (error) {
    shown = error instanceof URIError ? "URIError" : "other";
  }
  return shown;
}

async function singleAwait(fail: string): Promise<string> {
  try {
    const value = await later("x", fail);
    return `${value}.`;
  } catch (error) {
    return error instanceof Error ? `[${error.message}]` : "?";
  }
}

// The last line of each `try` body assigns a local whose name starts with
// `return`, `break` or `continue`; the body still steps over its handler.
function guarded(limit: number): number {
  if (limit > 100) throw new Error("over " + limit);
  return limit;
}

function jumpNames(limit: number): string {
  let returned = 0;
  let breaker = 0;
  let continued = 0;
  let return_value = 0;
  try { guarded(limit); guarded(limit + 1); returned = 5; } catch (e) { return "caught " + returned; }
  try { guarded(limit); guarded(limit + 2); breaker = returned + 1; } catch (e) { breaker = -1; }
  try { guarded(limit); guarded(limit + 3); continued = breaker + 1; } catch (e) { continued = -1; }
  try { guarded(limit); guarded(limit + 4); return_value = continued + 1; } catch (e) { return_value = -1; }
  return "ok " + returned + " " + breaker + " " + continued + " " + return_value;
}

function jumpNamesInClosure(limits: number[]): string[] {
  return limits.map((limit) => {
    let breaker = 0;
    let continued = 0;
    try { guarded(limit); guarded(limit + 2); breaker = limit + 1; } catch (e) { breaker = -1; }
    try { guarded(limit); guarded(limit + 3); continued = breaker + 1; } catch (e) { return "caught " + breaker; }
    return "ok " + breaker + " " + continued;
  });
}

function jumpNamesInLoop(limits: number[]): string {
  let out = "";
  for (const limit of limits) {
    let returned = 0;
    let return_value = 0;
    try { guarded(limit); guarded(limit + 1); returned = limit; } catch (e) { returned = -1; }
    try { guarded(limit); guarded(limit + 4); return_value = returned + 1; } catch (e) { out += "caught;"; continue; }
    out += returned + "/" + return_value + ";";
  }
  return out;
}

async function jumpNamesAsync(limit: number): Promise<string> {
  let breaker = 0;
  let continued = 0;
  try { await later("a", ""); guarded(limit + 2); breaker = limit + 1; } catch (e) { breaker = -1; }
  try { guarded(limit); await later("b", limit > 50 ? "b" : ""); continued = breaker + 1; } catch (e) { return "caught " + breaker; }
  return "ok " + breaker + " " + continued;
}

async function main(): Promise<void> {
  for (const fail of ["", "a", "bb", "ccc"]) {
    console.log("fallsThrough", fallsThrough(fail));
    console.log("handlerReturns", handlerReturns(fail));
    try {
      console.log("handlerRethrows", handlerRethrows(fail));
    } catch (error) {
      console.log("rethrown", error instanceof Error ? error.message : "?");
    }
    console.log("resultsEscape", resultsEscape(fail));
    console.log("withFinally", withFinally(fail, false));
    console.log("withFinally early", withFinally(fail, true));
    console.log("finallyOnly", finallyOnly(fail));
    console.log("inClosure", inClosure(["a", "b", "ccc"], fail));
  }
  console.log("withFinally", withFinally("zzzz", false));
  console.log(throwsDirectly(-1, ""), throwsDirectly(9, ""), throwsDirectly(1, ""));
  console.log(throwsDirectly(1, "left"), throwsDirectly(1, "right"));
  for (const fail of ["", "skip", "ab", "ab1", "last", "last0"]) {
    console.log("inLoop", inLoop(["ab", "skip", "last", "never"], fail));
  }
  for (const fail of ["", "ab", "cd!", "end"]) {
    console.log("aroundLoop", aroundLoop(["ab", "cd", "ef"], fail));
  }
  console.log(retries(1));
  console.log(retries(3));
  for (const fail of ["", "outer", "inner", "join", "tail"]) {
    console.log("nested", nested(fail, ""));
    console.log("nested", nested(fail, "rescue"));
    console.log("nested", nested(fail, "save"));
  }
  for (const fail of ["", "p", "qq", "qqx"]) {
    console.log("closureLoop", closureLoop(fail));
  }
  for (const fail of ["", "x", "yy", "zzz"]) {
    console.log("awaits", await awaits(fail));
  }
  for (const fail of ["", "only"]) {
    console.log("single", single(fail));
  }
  for (const fail of ["", "a", "ccc"]) {
    console.log("singleInLoop", singleInLoop(["a", "bb", "ccc", "d"], fail));
    console.log("singleInClosure", singleInClosure(["a", "bb", "ccc"], fail));
  }
  console.log(singlePanics("a%20b"), singlePanics("%"));
  console.log(await singleAwait(""), await singleAwait("x"));
  console.log(viaCallback([1, 2, 3], 0), viaCallback([1, 2, 3], 2), viaCallback([1], 99));
  for (const kind of ["one", "two", "three", "four", "five"]) {
    console.log("branches", branches(kind, ""), branches(kind, "two!"), branches(kind, "tail"));
  }
  for (const limit of [1, 97, 98, 99, 100]) {
    console.log("jumpNames", limit, jumpNames(limit));
  }
  console.log("jumpNamesInClosure", jumpNamesInClosure([1, 98, 99]).join(" | "));
  console.log("jumpNamesInLoop", jumpNamesInLoop([1, 97, 99, 100]));
  for (const limit of [1, 60, 99]) {
    console.log("jumpNamesAsync", limit, await jumpNamesAsync(limit));
  }
}

await main();
