function show(name: string): string { return "<" + name + ">"; }
function p(): void {
  const names: string[] = ["a", "ab", "NaN"];
  if (names.length > 0) {
    const last: string = names[names.length - 1];
    if (0 < names.length) { const other: string = names[0]; console.log(show(other)); }
    if (1 < names.length) { const second: string = names[1]; throw new Error(last); }
    console.log(show(last));
  }
  console.log(names.join());
}
try { p(); } catch (e) { console.log(e instanceof Error ? e.message : "?"); }
function caught(): void {
  const names: string[] = ["a", "b"];
  const add = (): void => { names.push("c"); };
  for (let at = 0; at < 3; at++) {
    try {
      const name: string = names[at];
      add();
      if (at > 0) { throw new Error(name + "!"); }
      console.log(name);
    } catch (error) {
      names.shift();
      add();
      console.log(error instanceof Error ? error.message : "?", names.join("|"));
    }
  }
}
caught();
