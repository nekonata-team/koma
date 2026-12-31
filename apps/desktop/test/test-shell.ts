import { writeFileSync } from "node:fs";
import { join } from "node:path";

// Login profiles can exit the shell or overwrite the OSC title after every command.
export function createTestShell(dir: string): string {
  if (process.platform === "win32") return "cmd.exe";
  const shell = join(dir, "test-shell");
  writeFileSync(shell, '#!/bin/sh\nexec /bin/bash --noprofile --norc "$@"\n', { mode: 0o700 });
  return shell;
}
