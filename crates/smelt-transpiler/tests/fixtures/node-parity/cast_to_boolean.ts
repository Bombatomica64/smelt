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

function word(flag: boolean): string {
  return flag ? "on" : "off";
}

row("handed on", (value) => value as boolean);
row("typeof", (value) => typeof (value as boolean));
row("equal", (value) => (value as boolean) === true);
row("tested", (value) => ((value as boolean) ? "yes" : "no"));
row("negated", (value) => !(value as boolean));
row("template", (value) => `<${value as boolean}>`);
row("parameter", (value) => word(value as boolean));
row("held", (value) => {
  const flag = value as boolean;
  return flag && !flag ? "both" : typeof flag;
});
