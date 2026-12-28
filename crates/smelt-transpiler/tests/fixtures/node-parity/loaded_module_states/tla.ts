console.log("tla start");
const waited = await new Promise<number>((resolve) => setTimeout(() => resolve(7), 5));
console.log("tla end");
export const value = waited * 2;
