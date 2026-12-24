function f(o?: number, u?: unknown, s = "4", d = new Date(5), b = true): void {
  if (o !== undefined) console.log(-o);
  console.log(-o!, -(s as unknown as number));
}
f(3); const xs = [1, 2]; console.log(-xs[0]!, -xs[1]);
const z: any = "7"; console.log(-z);
