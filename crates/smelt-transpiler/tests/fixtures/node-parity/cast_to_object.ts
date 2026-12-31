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

interface Entry {
  q: number;
}
function field(entry: Entry): number {
  return entry.q;
}

row("handed on", (value) => value as Entry);
row("the same object", (value) => (value as Entry) === value);
row("typeof", (value) => typeof (value as Entry));
row("tested", (value) => ((value as Entry) ? "yes" : "no"));
row("field", (value) => (value as Entry).q);
row("optional field", (value) => (value as Entry | null)?.q);
row("dictionary entry", (value) => (value as Record<string, unknown>)["q"]);
row("dictionary keys", (value) => Object.keys(value as Record<string, unknown>).length);
row("parameter", (value) => field(value as Entry));
