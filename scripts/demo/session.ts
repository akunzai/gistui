// Shared setup for the tcut recordings. Both the GIF (`demo.video.ts`) and the
// still screenshots (`demo.stills.ts`) drive the real `gistui` binary against
// the same fake `gh` and the same seeded workspace — only the terminal size and
// the keystrokes differ.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export const rootDir = process.cwd();

/** An isolated, self-deleting workspace for one recording. */
export function createWorkspace(prefix: string) {
  const castDir = mkdtempSync(join(tmpdir(), prefix));

  process.on("exit", () => {
    try {
      rmSync(castDir, { recursive: true, force: true });
    } catch {
      // Cleanup must not replace a successful render with an exit error.
    }
  });

  return { castDir, demoHome: join(castDir, "home") };
}

/**
 * Starts the loopback raw-file server that the fake `gh`'s `raw_url`s point at (gistui
 * reads file text over HTTP from `raw_url`, not through `gh`), and waits for its port
 * file. It runs from this process rather than the recorded shell, so it never shows on
 * camera, and it is killed when the recording ends. Call after the store is seeded.
 */
export async function startRawServer(demoHome: string) {
  const server = spawn("python3", [join(rootDir, "scripts/demo/raw-server.py")], {
    env: { ...process.env, GISTUI_DEMO_HOME: demoHome },
    stdio: "ignore",
  });
  // Unref'd so a live child does not keep tcut from exiting; the exit hook then kills it.
  server.unref();
  process.on("exit", () => server.kill());
  const portFile = join(demoHome, "state", "raw-port");
  for (let i = 0; i < 100 && !existsSync(portFile); i++) {
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  if (!existsSync(portFile)) throw new Error("raw-server.py did not publish its port");
}

/**
 * Builds the binary, puts the fake `gh` first on PATH, seeds the fake gists and
 * the local working directory, and leaves the shell sitting in that directory.
 * Call inside `t.hide` — none of this belongs on camera.
 */
export async function prepare(t: any, demoHome: string) {
  await t.run("cargo build --release");

  await t.run(`export GISTUI_DEMO_HOME=${JSON.stringify(demoHome)}`);
  await t.run(`export XDG_CONFIG_HOME="$GISTUI_DEMO_HOME/xdg"`);
  await t.run(`export XDG_CACHE_HOME="$GISTUI_DEMO_HOME/xdg/cache"`);
  await t.run(`mkdir -p "$GISTUI_DEMO_HOME/bin"`);
  await t.run(`cp "${rootDir}/scripts/demo/fake-gh" "$GISTUI_DEMO_HOME/bin/gh"`);
  await t.run(`chmod +x "$GISTUI_DEMO_HOME/bin/gh"`);
  await t.run(`export PATH="$GISTUI_DEMO_HOME/bin:${rootDir}/target/release:$PATH"`);
  await t.run("unset NO_COLOR");
  await t.run(`python3 "${rootDir}/scripts/demo/seed.py"`);
  await startRawServer(demoHome);
  // The gist-list cache follows `dirs::cache_dir()`, which is `$HOME/Library/Caches` on
  // macOS and ignores XDG_CACHE_HOME there, so only a scratch HOME keeps the fake catalog
  // out of the user's real cache. Set last: the steps above may need the real HOME.
  await t.run(`export HOME="$GISTUI_DEMO_HOME"`);
  await t.run(`cd "$GISTUI_DEMO_HOME/work"`);
  await t.clear();
}
