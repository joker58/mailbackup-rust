import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(process.cwd());
const debug = process.argv.includes("--debug");
const profile = debug ? "debug" : "release";
const exeName = process.platform === "win32" ? "mailbackup-cli.exe" : "mailbackup-cli";
const serviceName = process.platform === "win32" ? "mailbackup-service.exe" : "mailbackup-service";

function hostTriple() {
  const output = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const line = output.split(/\r?\n/).find((value) => value.startsWith("host: "));
  if (!line) throw new Error("rustc -vV did not report a host triple");
  return line.slice("host: ".length).trim();
}

const target = process.env.TAURI_ENV_TARGET_TRIPLE?.trim() || hostTriple();
const args = ["build", "-p", "mailbackup-cli"];
if (!debug) args.push("--release");
execFileSync("cargo", args, { cwd: root, stdio: "inherit" });
const serviceArgs = ["build", "-p", "mailbackup-cli", "--bin", "mailbackup-service"];
if (!debug) serviceArgs.push("--release");
execFileSync("cargo", serviceArgs, { cwd: root, stdio: "inherit" });

const candidates = [
  join(root, "target", target, profile, exeName),
  join(root, "target", profile, exeName)
];
const source = candidates.find((path) => existsSync(path));
if (!source) {
  throw new Error(`mailbackup-cli was built but not found at:\n${candidates.join("\n")}`);
}

const serviceSource = [
  join(root, "target", target, profile, serviceName),
  join(root, "target", profile, serviceName)
].find((path) => existsSync(path));
if (!serviceSource) {
  throw new Error(`mailbackup-service was built but not found`);
}

const suffix = process.platform === "win32" ? ".exe" : "";
const destinationDir = join(root, "src-tauri", "binaries");
mkdirSync(destinationDir, { recursive: true });
const destination = join(destinationDir, `mailbackup-cli-${target}${suffix}`);
copyFileSync(source, destination);
if (process.platform !== "win32") chmodSync(destination, 0o755);
const serviceDestination = join(destinationDir, `mailbackup-service-${target}${suffix}`);
copyFileSync(serviceSource, serviceDestination);
if (process.platform !== "win32") chmodSync(serviceDestination, 0o755);
console.log(
  `CLI sidecar ready: ${destination} (${statSync(destination).size} bytes, profile ${profile})`
);
console.log(
  `Service sidecar ready: ${serviceDestination} (${statSync(serviceDestination).size} bytes, profile ${profile})`
);
