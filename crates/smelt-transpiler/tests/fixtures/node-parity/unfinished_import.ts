// Waits for the module that imports it: see `loaded_modules.rs`.
export const value = 1;
console.log("main starts");
const m = await import("./back.ts");
console.log("never", m.z);
