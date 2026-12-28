type Failure = Error & { code?: string };

/** What an import that failed says, without the directory it ran in. */
function told(error: unknown): string {
  const failure = error as Failure;
  const [says, name, from] = failure.message.split("'");
  const last = (path: string | undefined) => path?.split("/").slice(-1)[0];
  return `${failure.name} ${failure.code}: ${says}${last(name)}${from?.split(" ").slice(0, 3).join(" ")}`;
}

/** The module is optional, as most programs ask for one. */
async function codec(): Promise<{ encode(text: string): string }> {
  try {
    // @ts-ignore
    const found = await import("fast-codec");
    return found.default;
  } catch (error) {
    if ((error as Failure).code !== "ERR_MODULE_NOT_FOUND") throw error;
    return { encode: (text) => text.toUpperCase() };
  }
}

console.log((await codec()).encode("plain"));

try {
  // @ts-ignore
  await import("./gone.ts");
  console.log("not reached");
} catch (error) {
  console.log(error instanceof Error, told(error));
}

// @ts-ignore
console.log(await import("../no/such.ts").catch(told));
// @ts-ignore
console.log(await import("@scope/none/part").catch(told));
// @ts-ignore
await import("node:nothing").catch((error: Failure) => console.log(error.code, error.message));

// @ts-ignore
const extra = await import("./extra.ts").catch(() => null);
console.log(extra?.name ?? "without it");

// Nothing is thrown where the import stands.
// @ts-ignore
const later = import("./gone.ts");
console.log("asked");
later.then(
  () => console.log("not reached"),
  (error: Failure) => console.log("then", error.code),
);

// Each import that fails has an error of its own.
const failures: unknown[] = [];
for (let count = 0; count < 2; count += 1) {
  // @ts-ignore
  await import("./gone.ts").catch((error: unknown) => failures.push(error));
}
console.log(failures.length, failures[0] === failures[1]);
