import { shouldSkipPackage } from "./index.ts";

function check(name: string, version: string, privateFlag: boolean, allow: boolean): void {
  console.log(shouldSkipPackage(
    { dir: "pkg", packageJson: { name, version, private: privateFlag } },
    { ignore: ["ignored"], allowPrivatePackages: allow },
  ));
}

check("visible", "1.0.0", false, false);
check("ignored", "1.0.0", false, true);
check("visible", "1.0.0", true, false);
check("visible", "1.0.0", true, true);
check("visible", "", false, true);
