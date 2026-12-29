// A pair that becomes a value of no known type is computed once, however many
// items it has: each function here counts its own calls.
let calls = 0;

function pair(items: number[]): [number[], number[]] {
  calls += 1;
  return [items.slice(0, 1), items.slice(1)];
}

function nested(text: string): [string, [number, string[]]] {
  calls += 1;
  return [text, [text.length, [text, text + "!"]]];
}

async function later(count: number): Promise<[number, string]> {
  calls += 1;
  return [count, "n" + count];
}

function maybe(count: number): [number, string] | undefined {
  calls += 1;
  return count > 0 ? [count, "some"] : undefined;
}

class Box {
  held: [string[], number] = [["a", "b"], 2];
  read(): [string[], number] {
    calls += 1;
    return this.held;
  }
}

function counted(label: string, value: unknown): void {
  console.log(label, JSON.stringify(value), calls);
  calls = 0;
}

async function main(): Promise<void> {
  // Called through a value of no known type.
  const anyPair: any = pair;
  counted("pair", anyPair([1, 2, 3]));
  const anyNested: any = nested;
  counted("nested", anyNested("ab"));
  const anyLater: any = later;
  counted("later", await anyLater(4));
  const anyMaybe: any = maybe;
  counted("maybe", anyMaybe(5));
  counted("absent", anyMaybe(0) === undefined);

  // Given directly where the type is not known.
  counted("direct pair", pair([4, 5]));
  counted("direct nested", nested("cd"));
  counted("direct later", await later(6));
  counted("direct maybe", maybe(7));

  // A pair that is held stays usable, and its lists stay the same lists.
  const box = new Box();
  const seen: unknown = box.held;
  counted("held", seen);
  counted("read", box.read());
  box.held[0].push("c");
  counted("after", box.held);
  counted("seen", seen);
}

main();
