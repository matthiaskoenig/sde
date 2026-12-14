import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const target = "wasm32-unknown-unknown";
const built = resolve(root, process.env.CARGO_TARGET_DIR ?? "target", target, "release", "sde_wasm.wasm");
const runtime = new URL("./runtime/sde.wasm", import.meta.url);

execFileSync("cargo", [
  "build", "--quiet", "--locked", "--release", "--target", target, "-p", "sde-wasm",
], { cwd: root, stdio: "inherit" });

if (process.argv.includes("--check")) {
  if (!readFileSync(built).equals(readFileSync(runtime))) {
    throw new Error("Runtime differs from the Rust build. Run npm run build.");
  }
} else {
  mkdirSync(new URL(".", runtime), { recursive: true });
  copyFileSync(built, runtime);
}
