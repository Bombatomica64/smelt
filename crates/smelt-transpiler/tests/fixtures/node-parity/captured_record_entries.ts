// An entry updated in place in a dictionary that a closure shares.

function counted(keys: string[]): string {
  let counts: Record<string, number> = {};
  const seed = (): void => {
    counts["c"] = 1;
  };
  seed();
  counts["a"] = (counts["a"] ?? 0) + 1;
  for (const key of keys) {
    counts[key] = (counts[key] ?? 0) + 1;
  }
  return JSON.stringify(counts);
}

function countedInside(keys: string[]): string {
  let counts: Record<string, number> = {};
  const count = (key: string): void => {
    counts[key] = (counts[key] ?? 0) + 1;
  };
  keys.forEach(count);
  keys.forEach((key) => {
    counts[key] = (counts[key] ?? 0) + 1;
  });
  return JSON.stringify(counts);
}

function replaced(): string {
  let counts: Record<string, number> = { a: 5 };
  const reset = (): void => {
    counts = { c: 1 };
  };
  counts["a"] = (counts["a"] ?? 0) + 1;
  const before = counts;
  reset();
  counts["a"] = (counts["a"] ?? 0) + 1;
  return JSON.stringify([before, counts]);
}

function grouped(words: string[]): string {
  let groups: Record<string, string[]> = {};
  const reset = (): void => {
    groups = { z: ["seed"] };
  };
  reset();
  for (const word of words) {
    (groups[word.slice(0, 1)] ??= []).push(word);
  }
  const add = (word: string): number => (groups["z"] ??= []).push(word);
  return `${add("zed")} ${JSON.stringify(groups)}`;
}

function groupedAfterTest(words: string[]): string {
  let groups: Record<string, string[]> = {};
  const reset = (): void => {
    groups = {};
  };
  reset();
  const add = (word: string): void => {
    const key = word.slice(0, 1);
    if (!Object.hasOwn(groups, key)) {
      groups[key] = [];
    }
    groups[key]!.push(word);
  };
  words.forEach(add);
  for (const word of words) {
    groups[word.slice(0, 1)]!.push(`${word}!`);
  }
  return JSON.stringify(groups);
}

function byNumber(): string {
  let counts: Record<number, number> = {};
  const seed = (): void => {
    counts[3] = 1;
  };
  seed();
  counts[3] = (counts[3] ?? 0) + 1;
  counts[4] = (counts[4] ?? 5) + 1;
  return JSON.stringify(counts);
}

function mapped(keys: string[]): string {
  let counts = new Map<string, number>();
  const seed = (): void => {
    counts = new Map([["a", 1]]);
  };
  seed();
  for (const key of keys) {
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return [...counts].join();
}

function throughItself(): string {
  let names: Record<string, string> = { a: "b" };
  const seed = (): void => {
    names["b"] = "c";
  };
  seed();
  names[names["a"]!] = (names[names["a"]!] ?? "") + "y";
  names["n"] = (names["n"] ?? "n") + "y";
  return JSON.stringify(names);
}

class Tally {
  text(keys: string[]): string {
    let counts: Record<string, number> = {};
    const seed = (): void => {
      counts["m"] = 1;
    };
    seed();
    for (const key of keys) {
      counts[key] = (counts[key] ?? 0) + 1;
    }
    return JSON.stringify(counts);
  }
}

const keys = ["a", "b", "a"];
console.log(counted(keys));
console.log(countedInside(keys));
console.log(replaced());
console.log(grouped(["ant", "bee", "asp"]));
console.log(groupedAfterTest(["ant", "bee", "asp"]));
console.log(byNumber());
console.log(mapped(keys));
console.log(throughItself());
console.log(new Tally().text(keys));
