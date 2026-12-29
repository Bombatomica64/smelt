// `Object.assign` between dictionaries that closures share: the target and a source
// may be the same variable, frozen or not, and an untyped function holds one of them.

function shown(f: () => unknown): string {
  try {
    return JSON.stringify(f());
  } catch (error) {
    return (error as Error).name + ": " + (error as Error).message;
  }
}

function write(target: any, key: string, value: unknown): void {
  target[key] = value;
}

function assigned(): void {
  const dict: Record<string, number> = { a: 1 };
  const more: Record<string, number> = { b: 2 };
  const words: Record<string, string> = { w: "x" };
  const steps: (() => unknown)[] = [
    () => Object.assign(dict, dict),
    () => Object.assign(dict, more, dict),
    () => Object.assign(more, dict, { c: 3 }),
    () => Object.assign(dict, more) === dict,
    () => Object.assign({}, dict, more),
    () => ({ ...dict, ...dict, d: 4 }),
    () => Object.assign(words, words, { v: "y" }),
  ];
  console.log(steps.map(shown).join("\n"));
  write(dict, "u", 5);
  console.log(dict, more, words);
  Object.freeze(dict);
  console.log(steps.map(shown).join("\n"));
  console.log(dict, more, words);
}
assigned();
