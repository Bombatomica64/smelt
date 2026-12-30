interface Narrow { v: number }
interface Wide { v: number | string }
function rename(o: Wide): void { o.v = "s"; }
async function load(value: any): Promise<any> { return value; }
async function run(): Promise<void> {
  const n: Narrow = { v: 1 };
  rename(n);
  const back: any = await load(n);
  console.log(back.v, JSON.stringify(n), n.v);
}
run();
