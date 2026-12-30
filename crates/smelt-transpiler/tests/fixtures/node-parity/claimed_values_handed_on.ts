export {};
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
interface User { name: string; age: number }
const user = {} as User;
function told(run: () => unknown): void { try { console.log(run()); } catch (error) { console.log((error as Error).name, (error as Error).message); } }
told(() => [get(user, "name")].length);
told(() => ({ age: get(user, "age") }));
told(() => ((name: string) => name.length)(get(user, "name")));
const age = get(user, "age");
told(() => [age, 1]);
function open<T>(value: T): T[] { return [value]; }
told(() => open<unknown>(get(user, "name")));
told(() => { const held: (string | undefined)[] = [get(user, "name")]; return held; });
