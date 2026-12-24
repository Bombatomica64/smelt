// A declaration without an initializer: every path assigns it before it is
// read, or some path (a branch, a closure, a thrown error, a later iteration)
// still sees `undefined`.

function overwritten(flag: boolean, base: number): number {
  let end: number;
  if (flag) {
    const doubled = base * 2;
    end = doubled + 1;
  } else {
    const halved = base / 2;
    end = halved - 1;
  }
  return end;
}

function overwrittenByCalls(flag: boolean): string {
  let label: string;
  let size: number;
  if (flag) {
    console.log("then");
    label = "a".repeat(3);
    size = label.length;
  } else {
    console.log("else");
    label = "b";
    size = 10;
  }
  return `${label}${size}`;
}

function bySwitch(kind: number): string {
  let name: string;
  switch (kind) {
    case 1:
      name = "one";
      break;
    case 2:
      name = "two";
      break;
    default:
      name = "many";
  }
  return name;
}

function oneBranchOnly(flag: boolean): string {
  let found: string | undefined;
  if (flag) {
    found = "yes";
  }
  return found === undefined ? "undefined" : found;
}

function seenByCatch(text: string): string {
  let parsed: { value: number } | undefined;
  try {
    parsed = JSON.parse(text) as { value: number };
  } catch {
    return `caught ${parsed === undefined}`;
  }
  return `parsed ${parsed.value}`;
}

function resetEachIteration(items: number[]): string[] {
  const out: string[] = [];
  for (const item of items) {
    let last: number | undefined;
    if (item > 1) {
      last = item;
    }
    out.push(`${last}`);
  }
  return out;
}

function resetSeenByClosure(): string[] {
  const out: string[] = [];
  let current: string | undefined = "first";
  const show = () => {
    out.push(`${current}`);
  };
  show();
  current = undefined;
  show();
  current = "second";
  show();
  return out;
}

function sharedAcrossBranches(flag: boolean): number[] {
  let count: number;
  if (flag) {
    const start = 10;
    count = start + 1;
  } else {
    const start = 20;
    count = start + 2;
  }
  const bump = () => {
    count += 1;
    return count;
  };
  const first = bump();
  return [first, bump(), count];
}

function keptAcrossIterations(limit: number): number {
  let x = 100;
  for (let i = 0; i < limit; i++) {
    if (i % 2 === 0) {
      const y = i * 3;
      x = y * 10;
    } else {
      const z = i + 1;
      x = x + z;
    }
  }
  return x;
}

function* stopped(log: string[]): Generator<number> {
  let step: string | undefined = "start";
  try {
    step = undefined;
    yield 1;
    step = "resumed";
    yield 2;
  } finally {
    log.push(`${step}`);
  }
}

async function awaited(flag: boolean): Promise<number> {
  let value: number;
  if (flag) {
    value = await Promise.resolve(7);
  } else {
    value = 8;
  }
  return value + 1;
}

console.log(overwritten(true, 10), overwritten(false, 10));
console.log(overwrittenByCalls(true), overwrittenByCalls(false));
console.log(bySwitch(1), bySwitch(2), bySwitch(3));
console.log(oneBranchOnly(true), oneBranchOnly(false));
console.log(seenByCatch('{"value": 4}'), seenByCatch("{"));
console.log(resetEachIteration([2, 1, 3, 0]).join());
console.log(resetSeenByClosure().join());
console.log(sharedAcrossBranches(true).join(), sharedAcrossBranches(false).join());
console.log(keptAcrossIterations(0), keptAcrossIterations(3), keptAcrossIterations(4));
const log: string[] = [];
for (const _ of stopped(log)) {
  break;
}
for (const _ of stopped(log)) {
}
console.log(log.join());
console.log(await awaited(true), await awaited(false));

function nestedBranches(outer: boolean, inner: boolean): string {
  let kind: string;
  if (outer) {
    if (inner) {
      kind = "both";
    } else {
      kind = "outer";
    }
  } else {
    kind = "none";
  }
  return kind;
}

function nestedThenMore(outer: boolean, inner: boolean): number {
  let total: number;
  if (outer) {
    console.log("outer");
    if (inner) {
      total = 1;
    } else {
      total = 2;
    }
    total += 10;
  } else {
    total = 3;
  }
  return total;
}

function assignedInLoop(items: number[]): string {
  let sign: string;
  let out = "";
  for (const item of items) {
    if (item > 0) {
      sign = "+";
    } else {
      sign = "-";
    }
    out += sign;
  }
  return out;
}

console.log(nestedBranches(true, true), nestedBranches(true, false), nestedBranches(false, true));
console.log(nestedThenMore(true, true), nestedThenMore(true, false), nestedThenMore(false, true));
console.log(assignedInLoop([1, -1, 2]));
