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

function length(text: string): number {
  return text.length;
}
function initial(text: string): string {
  return text.charAt(0);
}

row("handed on", (value) => value as string);
row("in a list", (value) => [value as string]);
row("in an object", (value) => ({ name: value as string }));
row("typeof", (value) => typeof (value as string));
row("equal", (value) => (value as string) === "text");
row("tested", (value) => ((value as string) ? "yes" : "no"));
row("template", (value) => `<${value as string}>`);
row("joined", (value) => (value as string) + "!");
row("two joined", (value) => (value as string) + (value as string));
row("length", (value) => (value as string).length);
row("method", (value) => (value as string).toUpperCase());
row("optional method", (value) => (value as string | undefined)?.toUpperCase());
row("parameter", (value) => length(value as string));
row("parameter with a method", (value) => initial(value as string));
row("held and tested", (value) => {
  const text = value as string;
  if (text === null) return "nothing";
  return text;
});
row("held and used twice", (value) => {
  const text = value as string;
  return text.startsWith("t") ? text.slice(1) : text.trim();
});
row("held for a closure", (value) => {
  const text = value as string;
  const read = (): string => text;
  return typeof read();
});
row("in a loop", (value) => {
  const text = value as string;
  let found = 0;
  for (let index = 0; index < 3; index += 1) {
    if (text.endsWith("t")) found += 1;
  }
  return found;
});
