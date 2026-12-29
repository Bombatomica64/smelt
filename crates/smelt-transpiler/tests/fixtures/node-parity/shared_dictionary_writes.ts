// Writes of a dictionary that closures share and an untyped function holds, where the
// value, the key or the loop reads the same variable.

function shown(f: () => unknown): string {
  try {
    return JSON.stringify(f()) ?? "undefined";
  } catch (error) {
    return (error as Error).name + ": " + (error as Error).message;
  }
}

function write(target: any, key: string, value: unknown): void {
  target[key] = value;
}

function sum(d: Record<string, number>): number {
  let n = 0;
  for (const key in d) n += d[key];
  return n;
}

function lastKey(d: Record<string, number>): string {
  const keys = Object.keys(d);
  return keys[keys.length - 1];
}

function visit(run: (held: any) => unknown): void {
  let dict: Record<string, number> = { a: 1, b: 2 };
  let lists: Record<string, number[]> = { p: [1] };
  let maybe: Record<string, number | undefined> = { m: undefined };
  const key = (): string => lastKey(dict);
  const steps: (() => unknown)[] = [
    () => (dict["c"] = sum(dict)),
    () => (dict[lastKey(dict)] = dict["a"] + sum(dict)),
    () => (dict[key()] += sum(dict)),
    () => (dict["a"] += dict["b"]),
    () => dict["a"]++,
    () => ++dict[key()],
    () => (dict["n"] ??= sum(dict)),
    () => (dict["a"] &&= sum(dict)),
    () => (dict["z"] ||= dict["a"]),
    () => (maybe["m"] ??= sum(dict)),
    () => (maybe["k"] ??= maybe["m"]),
    () => delete dict[lastKey(dict)],
    () => delete dict[key()],
    () => {
      for (const k in dict) dict[k] = dict[k] + 1;
      return dict;
    },
    () => {
      for (const k in dict) dict[k + k] = sum(dict);
      return dict;
    },
    () => {
      for (const k in dict) if (dict[k] > 20) delete dict[k];
      return dict;
    },
    () => {
      for (const [k, v] of Object.entries(dict)) dict[k] = v + sum(dict);
      return dict;
    },
    () => {
      Object.keys(dict).forEach((k) => { dict[k] = sum(dict) - dict[k]; });
      return dict;
    },
    () => (dict = { ...dict, s: sum(dict), ...dict }),
    () => ({ ...dict, [key()]: sum(dict) }),
    () => (lists["p"] = [...lists["p"], lists["p"].length]),
    () => (lists["q"] ??= []).push(sum(dict)),
    () => lists["p"].push(lists["p"].length, Object.keys(lists).length),
    () => (lists[Object.keys(lists)[0]] = Object.keys(lists).map((k) => lists[k].length)),
    () => Object.entries(dict).map(([k, v]) => (dict[k] = v * 2)),
    () => key() in dict && dict.hasOwnProperty(key()),
    () => ([dict["a"], dict["b"]] = [dict["b"] ?? 7, dict["a"] ?? 8]),
    () => Object.assign(dict, { [key()]: sum(dict) }, dict),
    () => Object.fromEntries(Object.entries(dict).filter(([k]) => dict[k] > 1)),
    () => JSON.stringify(dict) + sum(dict),
    () => run(dict),
    () => run(lists),
    () => run(maybe),
  ];
  console.log(steps.map(shown).join("\n"));
  write(dict, "u", 5);
  write(lists, "u", [5]);
  write(maybe, "u", 6);
  console.log(steps.map(shown).join("\n"));
  console.log(dict, lists, maybe);
  Object.freeze(dict);
  Object.preventExtensions(lists);
  console.log(steps.map(shown).join("\n"));
  console.log(dict, lists, maybe);
}

visit((held) => {
  held.more = held.a;
  return Object.keys(held).length;
});
visit((held) => {
  for (const k in held) held[k + "_"] = held[k];
  return Object.keys(held).length;
});
export {};
