const held: Record<string, unknown> = JSON.parse(
  '{"number":5,"text":"text","digits":"12","truth":true,"null":null,"list":[1,2],"texts":["a","b"],"object":{"q":1}}',
);
const keys: string[] = [...Object.keys(held), "absent"];

function shown(value: unknown): string {
  return `${typeof value} ${String(JSON.stringify(value))}`;
}

// What `use` answers for a value of every kind, one line per kind of value.
function row(name: string, use: (value: unknown) => unknown): void {
  console.log(`${name}:`);
  for (const key of keys) {
    let answer = "";
    try {
      answer = shown(use(held[key]));
    } catch (error) {
      answer = error instanceof TypeError ? "TypeError" : "another error";
    }
    console.log(`  ${key} -> ${answer}`);
  }
}

function count(items: number[]): number {
  return items.length;
}

row("handed on", (value) => value as number[]);
row("the same list", (value) => (value as number[]) === value);
row("typeof", (value) => typeof (value as number[]));
row("tested", (value) => ((value as number[]) ? "yes" : "no"));
row("length", (value) => (value as number[]).length);
row("first", (value) => (value as number[])[0]);
row("map", (value) => (value as number[]).map((item) => item + 1));
row("join", (value) => (value as number[]).join("-"));
row("spread", (value) => [...(value as number[])].length);
row("for of", (value) => {
  let seen = 0;
  for (const item of value as number[]) seen += item === item ? 1 : 1;
  return seen;
});
row("parameter", (value) => count(value as number[]));
row("held", (value) => {
  const items = value as number[];
  return items === null ? "nothing" : items;
});
