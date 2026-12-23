import { isObjectRecord } from "../../shared/record.js";
import { safeStorage, type Session, WebContentsView } from "electron";
import { existsSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

interface SessionCookie {
  name: string;
  value: string;
  domain: string;
  path: string;
  secure: boolean;
  httpOnly: boolean;
  sameSite?: "Strict" | "Lax" | "None";
  session: boolean;
  partitionKey?: unknown;
  partitionKeyOpaque?: boolean;
}

const sameSite = { Strict: "strict", Lax: "lax", None: "no_restriction" } as const;

function sessionCookies(value: unknown): SessionCookie[] {
  if (!isObjectRecord(value) || !Array.isArray(value.cookies)) return [];
  return value.cookies.filter(
    (c: unknown): c is SessionCookie =>
      isObjectRecord(c) &&
      c.session === true &&
      !c.partitionKey &&
      !c.partitionKeyOpaque &&
      typeof c.name === "string" &&
      typeof c.value === "string" &&
      typeof c.domain === "string" &&
      typeof c.path === "string" &&
      typeof c.secure === "boolean" &&
      typeof c.httpOnly === "boolean" &&
      (c.sameSite === undefined ||
        c.sameSite === "None" ||
        c.sameSite === "Strict" ||
        c.sameSite === "Lax"),
  );
}

async function canEncrypt() {
  return (
    (await safeStorage.isAsyncEncryptionAvailable()) &&
    (process.platform !== "linux" || safeStorage.getSelectedStorageBackend() !== "basic_text")
  );
}

export async function saveSessionCookies(session: Session) {
  const dir = session.storagePath;
  if (!dir || !(await canEncrypt())) return;
  // Electron's cookies.get drops partition keys. Never restore a partitioned cookie as global.
  const view = new WebContentsView({ webPreferences: { session, sandbox: true } });
  try {
    const client = view.webContents.debugger;
    client.attach();
    const saved = sessionCookies(await client.sendCommand("Network.getAllCookies"));
    if (saved.length) {
      const data = await safeStorage.encryptStringAsync(JSON.stringify({ dir, cookies: saved }));
      writeFileSync(join(dir, "session-cookies.bin"), data, { mode: 0o600 });
    }
  } finally {
    view.webContents.close();
  }
}

export async function restoreSessionCookies(session: Session) {
  const dir = session.storagePath;
  if (!dir) return;
  const file = join(dir, "session-cookies.bin");
  if (!existsSync(file)) return;
  const data = readFileSync(file);
  // Consume once so a subsequent logout cannot be undone by a stale snapshot.
  unlinkSync(file);
  if (!(await canEncrypt())) return;
  const { result } = await safeStorage.decryptStringAsync(data);
  const saved: unknown = JSON.parse(result);
  if (!isObjectRecord(saved) || saved.dir !== dir) return;
  const restored = await Promise.allSettled(
    sessionCookies(saved).map((c) =>
      session.cookies.set({
        url: `https://${c.domain.replace(/^\./, "")}/`,
        ...(c.domain.startsWith(".") ? { domain: c.domain } : {}),
        name: c.name,
        value: c.value,
        path: c.path,
        secure: c.secure,
        httpOnly: c.httpOnly,
        sameSite: c.sameSite ? sameSite[c.sameSite] : "unspecified",
      }),
    ),
  );
  if (restored.some((r) => r.status === "rejected"))
    console.warn("Some session cookies could not be restored");
}
