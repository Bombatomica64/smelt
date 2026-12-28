import { both, failing, limited } from "./work.ts";

async function main(): Promise<void> {
  console.log(await limited("one"));
  const [two, three] = await Promise.all([limited("two"), both(3.5, 4)]);
  console.log(two, three);
  try {
    await failing("four");
  } catch (error) {
    console.log(error instanceof Error ? error.message : "no error");
  }
}

void main();
