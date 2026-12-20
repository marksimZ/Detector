import { execSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const rootDir = path.resolve(import.meta.dirname, "..");
const exePath = path.join(rootDir, "src-tauri", "target", "release", "detector.exe");
const noLaunch = process.argv.includes("--no-launch");

console.log("[Detector] Stopping any running detector.exe...");
try {
  execSync('powershell -NoProfile -Command "Get-Process detector -ErrorAction SilentlyContinue | Stop-Process -Force"', {
    stdio: "inherit",
  });
} catch {
  // ignore if not running
}

console.log("[Detector] Building latest release executable in-place...");
execSync("npx tauri build --no-bundle", {
  cwd: rootDir,
  stdio: "inherit",
});

if (!fs.existsSync(exePath)) {
  throw new Error(`Expected release binary not found: ${exePath}`);
}

console.log(`[Detector] Updated in-place: ${exePath}`);

if (!noLaunch) {
  console.log("[Detector] Launching updated Detector...");
  const child = spawn(exePath, [], {
    cwd: rootDir,
    detached: true,
    stdio: "ignore",
  });
  child.unref();
}
