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

function half(count: number): number {
  return count / 2;
}

row("handed on", (value) => value as number);
row("in a list", (value) => [value as number]);
row("typeof", (value) => typeof (value as number));
row("equal", (value) => (value as number) === 5);
row("tested", (value) => ((value as number) ? "yes" : "no"));
row("template", (value) => `<${value as number}>`);
row("times", (value) => (value as number) * 2);
row("negated", (value) => -(value as number));
row("less", (value) => (value as number) < 10);
row("plus", (value) => (value as number) + 1);
row("method", (value) => (value as number).toFixed(1));
row("parameter", (value) => half(value as number));
row("held and used twice", (value) => {
  const count = value as number;
  return count > 3 ? count * 10 : count - 1;
});
row("in a loop", (value) => {
  const count = value as number;
  let sum = 0;
  for (let index = 0; index < 3; index += 1) sum += count * index;
  return sum;
});
