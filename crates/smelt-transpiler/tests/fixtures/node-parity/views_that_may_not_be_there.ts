// A name that starts as something else and may be given an element, by a loop, an arm
// or a branch that may not run. The list is written after it. Each is run with an
// empty list and with full ones.
type Show = (item: string) => string;
function byWhile(items: string[], first: string, show: Show): string {
  let row = first;
  let at = 0;
  while (at < items.length) {
    const one = items[at];
    row = one;
    at += 1;
  }
  const text = show(row);
  items.push(text);
  return text;
}
function byDo(items: string[], first: string, show: Show): string {
  let row = first;
  let at = 0;
  do {
    const one = items[at] ?? "missing";
    row = one;
    at += 1;
  } while (at < items.length);
  const text = show(row);
  items.push(text);
  return text;
}
function bySwitch(items: string[], first: string, kind: number, show: Show): string {
  let row = first;
  switch (kind) {
    case 0: {
      const zero = items[0];
      row = zero;
      break;
    }
    case 1: {
      const one = items[1];
      row = one;
      break;
    }
    default:
      break;
  }
  const text = show(row);
  items.push(text);
  return text;
}
function bySwitchInLoop(items: string[], first: string, show: Show): string {
  let row = first;
  for (const one of items) {
    switch (one.length) {
      case 1:
        row = one;
        break;
      case 2:
        continue;
      default:
        row = "long";
    }
  }
  const text = show(row);
  items.push(text);
  return text;
}
function byCatch(items: string[], first: string, show: Show): string {
  let row = first;
  try {
    for (const one of items) {
      row = one;
      if (one === "stop") throw new Error("stopped");
    }
  } catch {
    row = row + " caught";
  }
  const text = show(row);
  items.push(text);
  return text;
}
function inTry(items: string[], first: string, show: Show): string {
  let row = first;
  for (const one of items) {
    try {
      row = one;
      show(row);
    } catch {
      items.length = 0;
      break;
    }
  }
  const text = row + items.length;
  items.push(text);
  return text;
}
function byFinally(items: string[], first: string, show: Show): string {
  let row = first;
  try {
    for (const one of items) row = one;
  } finally {
    items.push(show(row));
  }
  return row + items.length;
}
function byIf(items: string[], first: string, show: Show): string {
  let row = first;
  for (const one of items) {
    if (one !== "skip") row = one;
  }
  const text = show(row);
  items.push(text);
  return text;
}
function byIfAlone(items: string[], first: string, wants: boolean, show: Show): string {
  let row = first;
  if (wants && items.length > 0) {
    const one = items[0];
    row = one;
  }
  const text = show(row);
  items.push(text);
  return text;
}
function byLabel(rows: string[][], first: string, show: Show): string {
  let row = first;
  outer: for (const cells of rows) {
    for (const cell of cells) {
      if (cell === "next") continue outer;
      if (cell === "end") break outer;
      row = cell;
    }
  }
  const text = show(row);
  rows.push([text]);
  return text;
}
function byInner(rows: string[][], first: string, show: Show): string {
  let row = first;
  for (const cells of rows) {
    for (const cell of cells) row = cell;
    cells.push("more");
  }
  const text = show(row);
  rows.length = 0;
  return text;
}
type Named = { name: string; tags: string[] };
function byPart(items: Named[], first: string, show: Show): string {
  let row = first;
  for (const one of items) row = one.name;
  const text = show(row);
  items.push({ name: text, tags: [] });
  return text;
}
function byPartOfPart(items: Named[], first: string, show: Show): string {
  let row = first;
  for (const one of items) {
    const tag = one.tags[0];
    row = tag;
  }
  const text = show(row);
  items.length = 0;
  return text;
}
function byRecord(items: Named[], first: Named, show: Show): string {
  let row = first;
  for (const one of items) row = one;
  const text = show(row.name);
  items.push({ name: text, tags: [] });
  return text + row.tags.length;
}
function inClosure(items: string[], first: string, show: Show): string {
  const find = (): string => {
    let row = first;
    for (const one of items) row = one;
    const text = show(row);
    items.push(text);
    return text;
  };
  return find() + find();
}
function byTwo(items: string[], more: string[], first: string, show: Show): string {
  let row = first;
  let seen = first;
  for (const one of items) {
    seen = row;
    row = one;
  }
  const text = show(row) + show(seen);
  more.push(text);
  items.push(text);
  return text;
}
function again(items: string[], first: string, show: Show): string {
  let all = "";
  let row = first;
  for (let turn = 0; turn < 2; turn++) {
    for (const one of items) row = one;
    all += show(row);
    items.push("turn" + turn);
  }
  return all;
}
function* yielded(items: string[], first: string): Generator<string> {
  let row = first;
  for (const one of items) row = one;
  yield row;
  items.push("later");
  yield row + items.length;
}
async function awaited(items: string[], first: string, show: Show): Promise<string> {
  let row = first;
  for (const one of items) row = one;
  await null;
  const text = show(row);
  items.push(text);
  return text + row;
}
const show: Show = item => {
  if (item === "bad") throw new Error("bad");
  return item + "!";
};
const lists: string[][] = [[], ["a"], ["a", "bb", "skip"], ["a", "stop", "ccc"], ["a", "bad"]];
for (const list of lists) {
  const own = (): string[] => [...list];
  const attempt = (run: () => string): string => {
    try {
      return run();
    } catch (error) {
      return "threw " + (error as Error).message;
    }
  };
  const answers = [
    attempt(() => byWhile(own(), "f", show)),
    attempt(() => byDo(own(), "f", show)),
    attempt(() => bySwitch(own(), "f", list.length === 0 ? 2 : 0, show)),
    attempt(() => bySwitchInLoop(own(), "f", show)),
    attempt(() => byCatch(own(), "f", show)),
    attempt(() => inTry(own(), "f", show)),
    attempt(() => byFinally(own(), "f", show)),
    attempt(() => byIf(own(), "f", show)),
    attempt(() => byIfAlone(own(), "f", true, show)),
    attempt(() => byLabel([], "f", show)),
    attempt(() => byLabel([own(), ["next", "x"], own()], "f", show)),
    attempt(() => byLabel([own(), ["y", "end", "x"], own()], "f", show)),
    attempt(() => byInner([own(), own()], "f", show)),
    attempt(() => byInner([], "f", show)),
    attempt(() => byPart(list.map(name => ({ name, tags: ["t"] })), "f", show)),
    attempt(() => byPartOfPart(list.map(name => ({ name, tags: [name + "t"] })), "f", show)),
    attempt(() => byRecord(list.map(name => ({ name, tags: ["t"] })), { name: "f", tags: [] }, show)),
    attempt(() => inClosure(own(), "f", show)),
    attempt(() => byTwo(own(), own(), "f", show)),
    attempt(() => again(own(), "f", show)),
    attempt(() => [...yielded(own(), "f")].join("/")),
  ];
  console.log(list.join(",") + ": " + answers.join(" "));
}
async function main(): Promise<void> {
  console.log(await awaited([], "f", show), await awaited(["a", "b"], "f", show));
}
void main();
