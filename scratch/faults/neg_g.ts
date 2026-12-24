function g(words: string[]): string {
  let groups: Record<string, string[]> = {};
  const reset = (): void => { groups = {}; };
  reset();
  for (const word of words) {
    const key = word.slice(0, 1);
    if (!Object.hasOwn(groups, key)) { groups[key] = []; }
    groups[key]!.push(word);
  }
  return JSON.stringify(groups);
}
console.log(g(["ant", "bee", "asp"]));
