function t(name: string, h: () => unknown): void { try { console.log(name, h()); } catch (e) { console.log(name, e instanceof TypeError); } }
const p: [number, string] = [1, "one"];
const raw = p as (number | string)[];
raw[0] = "text";
t("read other arm", () => String(p[0]));
t("typeof other arm", () => typeof p[0]);
t("use other arm", () => p[0].toFixed(1));
raw.length = 1;
t("read gone", () => p[1] === undefined);
t("use gone", () => p[1].length);
t("json", () => JSON.stringify(p));
raw.push("back", "more");
t("length", () => p.length);
t("read back", () => p[1].length);
