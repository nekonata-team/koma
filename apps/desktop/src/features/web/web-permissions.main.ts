import { isObjectRecord } from "../../shared/record.js";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export type SitePermissionKind =
  | "camera"
  | "microphone"
  | "geolocation"
  | "desktopCapture"
  | "localNetwork"
  | "loopbackNetwork"
  | "other";

export interface SitePermissionRecord {
  camera?: boolean;
  microphone?: boolean;
  geolocation?: boolean;
  desktop_capture?: boolean;
  local_network?: boolean;
  loopback_network?: boolean;
}

export interface PermissionPromptRequest {
  origin: string;
  permission: string;
  kinds: SitePermissionKind[];
  source?: Electron.WebContents | undefined;
}

export interface DisplayMediaPromptRequest {
  origin: string;
  source?: Electron.WebContents | undefined;
  videoRequested: boolean;
  audioRequested: boolean;
}

export interface AuthPromptRequest {
  komaId: string;
  url: string;
  host: string;
  port: number;
  realm: string;
  scheme: string;
  isProxy: boolean;
}

export interface AuthCredentials {
  username: string;
  password: string;
}

export interface DownloadRequestInfo {
  komaId: string;
  url: string;
  filename: string;
  mimeType: string;
  totalBytes: number;
}

export interface DownloadUpdateEvent {
  id: number;
  komaId: string;
  url: string;
  filename: string;
  savePath: string;
  state: "progressing" | "completed" | "cancelled" | "interrupted";
  receivedBytes: number;
  totalBytes: number;
}

export interface WebPermissionManagerOptions {
  stateDir?: string | undefined;
  isPrivate?: boolean | undefined;
  onPrompt?:
    | ((req: PermissionPromptRequest) => Promise<boolean | null> | boolean | null)
    | undefined;
  sourceForFrame?: ((frame: Electron.WebFrameMain) => Electron.WebContents | undefined) | undefined;
  onDisplayMediaSelect?:
    | ((req: DisplayMediaPromptRequest) => Promise<Electron.Streams | null>)
    | undefined;
  onDownloadRequest?:
    | ((req: DownloadRequestInfo) => Promise<string | null> | string | null)
    | undefined;
  onDownloadUpdate?: ((ev: DownloadUpdateEvent, cancel?: () => void) => void) | undefined;
  onAuthRequest?:
    | ((req: AuthPromptRequest) => Promise<AuthCredentials | null> | AuthCredentials | null)
    | undefined;
  onBeforeUnload?: ((komaId: string, url: string) => boolean) | undefined;
}

const SITE_PERMISSIONS_FILE = "site_permissions.json";

const TEMPORARY_PROMPT_PERMISSIONS = new Set([
  "clipboard-read",
  "clipboard-sanitized-write",
  "fullscreen",
  "pointerLock",
  "notifications",
  "mediaKeySystem",
  "midi",
  "midiSysex",
  "openExternal",
  "keyboardLock",
  "idle-detection",
  "sensors",
  "hid",
  "serial",
  "usb",
]);

function normalizeOrigin(rawUrlOrOrigin: string | undefined | null): string {
  const trimmed = (rawUrlOrOrigin ?? "").trim();
  if (!trimmed || trimmed === "null") {
    return "";
  }
  try {
    const parsed = new URL(trimmed);
    if (parsed.origin && parsed.origin !== "null") {
      return parsed.origin;
    }
    return "";
  } catch {
    return "";
  }
}

function resolvePermissionKinds(
  permission: string,
  details?: { mediaTypes?: string[] },
): SitePermissionKind[] {
  if (permission === "media") {
    const mediaTypes = details?.mediaTypes ?? [];
    if (mediaTypes.length === 0) {
      return ["camera", "microphone"];
    }
    const kinds: SitePermissionKind[] = [];
    if (mediaTypes.includes("video")) {
      kinds.push("camera");
    }
    if (mediaTypes.includes("audio")) {
      kinds.push("microphone");
    }
    return kinds.length > 0 ? kinds : ["other"];
  }
  if (permission === "geolocation" || permission === "geolocation-approximate") {
    return ["geolocation"];
  }
  if (permission === "display-capture") {
    return ["desktopCapture"];
  }
  if (permission === "local-network") {
    return ["localNetwork"];
  }
  if (permission === "loopback-network") {
    return ["loopbackNetwork"];
  }
  if (permission === "local-network-access") {
    return ["localNetwork", "loopbackNetwork"];
  }
  return ["other"];
}

function getRecordValue(
  record: SitePermissionRecord,
  kind: SitePermissionKind,
): boolean | undefined {
  switch (kind) {
    case "camera":
      return record.camera;
    case "microphone":
      return record.microphone;
    case "geolocation":
      return record.geolocation;
    case "desktopCapture":
      return record.desktop_capture;
    case "localNetwork":
      return record.local_network;
    case "loopbackNetwork":
      return record.loopback_network;
    case "other":
    default:
      return undefined;
  }
}

function setRecordValue(
  record: SitePermissionRecord,
  kind: SitePermissionKind,
  granted: boolean,
): void {
  switch (kind) {
    case "camera":
      record.camera = granted;
      break;
    case "microphone":
      record.microphone = granted;
      break;
    case "geolocation":
      record.geolocation = granted;
      break;
    case "desktopCapture":
      record.desktop_capture = granted;
      break;
    case "localNetwork":
      record.local_network = granted;
      break;
    case "loopbackNetwork":
      record.loopback_network = granted;
      break;
    case "other":
      break;
  }
}

export class WebPermissionManager {
  private readonly stateDir: string | undefined;
  private readonly isPrivate: boolean;
  private readonly records = new Map<string, SitePermissionRecord>();
  private readonly attachedSessions = new WeakSet<object>();
  private readonly webContentsToKoma = new WeakMap<object, string>();
  private readonly onPrompt:
    | ((req: PermissionPromptRequest) => Promise<boolean | null> | boolean | null)
    | undefined;
  private readonly sourceForFrame: WebPermissionManagerOptions["sourceForFrame"];
  private readonly onDisplayMediaSelect:
    | ((req: DisplayMediaPromptRequest) => Promise<Electron.Streams | null>)
    | undefined;
  private readonly onDownloadRequest:
    | ((req: DownloadRequestInfo) => Promise<string | null> | string | null)
    | undefined;
  private nextDownloadId = 1;
  private readonly onDownloadUpdate: WebPermissionManagerOptions["onDownloadUpdate"];
  private readonly onAuthRequest:
    | ((req: AuthPromptRequest) => Promise<AuthCredentials | null> | AuthCredentials | null)
    | undefined;
  private readonly onBeforeUnload: ((komaId: string, url: string) => boolean) | undefined;

  constructor(options: WebPermissionManagerOptions = {}) {
    this.stateDir = options.stateDir;
    this.isPrivate = Boolean(options.isPrivate);
    this.onPrompt = options.onPrompt;
    this.sourceForFrame = options.sourceForFrame;
    this.onDisplayMediaSelect = options.onDisplayMediaSelect;
    this.onDownloadRequest = options.onDownloadRequest;
    this.onDownloadUpdate = options.onDownloadUpdate;
    this.onAuthRequest = options.onAuthRequest;
    this.onBeforeUnload = options.onBeforeUnload;
    this.load();
  }

  load(): void {
    this.records.clear();
    if (this.isPrivate || !this.stateDir) {
      return;
    }
    const path = join(this.stateDir, SITE_PERMISSIONS_FILE);
    if (!existsSync(path)) {
      return;
    }
    try {
      const raw = readFileSync(path, "utf8");
      const parsed: unknown = JSON.parse(raw);
      if (!isObjectRecord(parsed)) return;
      for (const [origin, record] of Object.entries(parsed)) {
        if (!isObjectRecord(record)) continue;
        const permissions: SitePermissionRecord = {};
        for (const key of [
          "camera",
          "microphone",
          "geolocation",
          "desktop_capture",
          "local_network",
          "loopback_network",
        ] as const) {
          const value = record[key];
          if (typeof value === "boolean") permissions[key] = value;
        }
        this.records.set(origin, permissions);
      }
    } catch {
      // Ignore malformed permission store and start fresh.
    }
  }

  private save(): void {
    if (this.isPrivate || !this.stateDir) {
      return;
    }
    mkdirSync(this.stateDir, { recursive: true });
    const path = join(this.stateDir, SITE_PERMISSIONS_FILE);
    const tmp = join(this.stateDir, `${SITE_PERMISSIONS_FILE}.tmp`);
    const obj: Record<string, SitePermissionRecord> = {};
    for (const [origin, record] of this.records.entries()) {
      obj[origin] = record;
    }
    writeFileSync(tmp, JSON.stringify(obj), "utf8");
    renameSync(tmp, path);
  }

  getStoredPermission(
    originOrUrl: string,
    permission: string,
    details?: { mediaTypes?: string[] },
  ): boolean | null {
    const origin = normalizeOrigin(originOrUrl);
    const kinds = resolvePermissionKinds(permission, details);
    if (!origin || kinds.includes("other")) {
      return null;
    }
    const record = this.records.get(origin);
    if (!record) {
      return null;
    }
    let allAllowed = true;
    for (const kind of kinds) {
      const value = getRecordValue(record, kind);
      if (value === false) {
        return false;
      }
      if (value === undefined) {
        allAllowed = false;
      }
    }
    return allAllowed ? true : null;
  }

  setStoredPermission(originOrUrl: string, kinds: SitePermissionKind[], granted: boolean): boolean {
    const origin = normalizeOrigin(originOrUrl);
    if (!origin || kinds.includes("other")) {
      return false;
    }
    const record = this.records.get(origin) ?? {};
    for (const kind of kinds) {
      setRecordValue(record, kind, granted);
    }
    this.records.set(origin, record);
    this.save();
    return true;
  }

  checkPermission(
    originOrUrl: string,
    permission: string,
    details?: { mediaTypes?: string[] },
  ): boolean {
    const origin = normalizeOrigin(originOrUrl);
    const kinds = resolvePermissionKinds(permission, details);
    if (!origin || kinds.includes("other")) {
      return false;
    }
    // Electron's check handler is boolean-only and cannot return "prompt".
    // Allow undecided managed permissions through so sites do not treat first-time
    // queries as permanently denied; interactive APIs still enforce requestPermission.
    return this.getStoredPermission(origin, permission, details) !== false;
  }

  async requestPermission(
    originOrUrl: string,
    permission: string,
    details?: { mediaTypes?: string[] },
    source?: Electron.WebContents,
  ): Promise<boolean> {
    const origin = normalizeOrigin(originOrUrl);
    const kinds = resolvePermissionKinds(permission, details);
    const stored = this.getStoredPermission(origin, permission, details);
    if (stored !== null) {
      return stored;
    }
    if (!origin || !this.onPrompt) return false;
    if (kinds.includes("other")) {
      // Prompt once for known device features without persisting; deny unknown permissions.
      if (!TEMPORARY_PROMPT_PERMISSIONS.has(permission)) return false;
      return (await this.onPrompt({ origin, permission, kinds, source })) === true;
    }
    const granted = await this.onPrompt({ origin, permission, kinds, source });
    if (granted === null) return false;
    this.setStoredPermission(origin, kinds, granted);
    return granted;
  }

  attachToSession(
    electronSession: Partial<
      Pick<
        Electron.Session,
        | "setPermissionCheckHandler"
        | "setPermissionRequestHandler"
        | "setDisplayMediaRequestHandler"
      >
    > & {
      on?(
        event: "will-download",
        listener: (
          event: Electron.Event,
          item: Electron.DownloadItem,
          contents: Electron.WebContents,
        ) => void,
      ): void;
    },
  ): void {
    if (!electronSession || this.attachedSessions.has(electronSession)) {
      return;
    }
    this.attachedSessions.add(electronSession);

    electronSession.setPermissionCheckHandler?.(
      (
        wc: { getURL?: () => string } | null,
        permission: string,
        requestingOrigin: string,
        details?: Electron.PermissionCheckHandlerHandlerDetails,
      ) => {
        const origin = requestingOrigin || wc?.getURL?.() || "";
        const type = details?.mediaType;
        return this.checkPermission(
          origin,
          permission,
          type === "audio" || type === "video" ? { mediaTypes: [type] } : undefined,
        );
      },
    );

    electronSession.setPermissionRequestHandler?.(
      async (
        wc: Electron.WebContents | null,
        permission: string,
        callback: (granted: boolean) => void,
        details?: { requestingUrl?: string; mediaTypes?: string[] },
      ) => {
        const origin = details?.requestingUrl || wc?.getURL?.() || "";
        const granted = await this.requestPermission(
          origin,
          permission,
          details,
          wc ?? undefined,
        ).catch(() => false);
        callback(granted);
      },
    );

    const selectDisplay = this.onDisplayMediaSelect;
    electronSession.setDisplayMediaRequestHandler?.(
      async (
        request: Electron.DisplayMediaRequestHandlerHandlerRequest,
        callback: (streams: Electron.Streams) => void,
      ) => {
        // Never pick a screen on behalf of the user.
        if (!selectDisplay || !request.frame) {
          callback({});
          return;
        }
        const origin = request.securityOrigin || request.frame.url || "";
        let selection: Electron.Streams | null = null;
        try {
          const source = this.sourceForFrame?.(request.frame);
          if (await this.requestPermission(origin, "display-capture", undefined, source)) {
            selection = await selectDisplay({
              origin: normalizeOrigin(origin),
              source,
              videoRequested: request.videoRequested,
              audioRequested: request.audioRequested,
            });
          }
        } catch {
          // A failed prompt denies capture.
        }
        callback(selection ?? {});
      },
    );

    electronSession.on?.(
      "will-download",
      (
        _event: unknown,
        item: {
          getURL(): string;
          getFilename(): string;
          getMimeType(): string;
          getTotalBytes(): number;
          getReceivedBytes(): number;
          getSavePath(): string;
          setSavePath(path: string): void;
          pause?(): void;
          resume?(): void;
          cancel(): void;
          on(event: string, listener: (...args: unknown[]) => void): void;
        },
        wc: object,
      ) => {
        const komaId = this.webContentsToKoma.get(wc) ?? "unknown";
        const info: DownloadRequestInfo = {
          komaId,
          url: item.getURL(),
          filename: item.getFilename(),
          mimeType: item.getMimeType(),
          totalBytes: item.getTotalBytes(),
        };

        const id = this.nextDownloadId++;
        const cancel = () => item.cancel();
        const report = (state: DownloadUpdateEvent["state"]) => {
          this.onDownloadUpdate?.(
            {
              id,
              komaId,
              state,
              url: item.getURL(),
              filename: item.getFilename(),
              savePath: item.getSavePath(),
              receivedBytes: item.getReceivedBytes(),
              totalBytes: item.getTotalBytes(),
            },
            state === "progressing" ? cancel : undefined,
          );
        };
        item.on("updated", () => report("progressing"));
        item.on("done", (_ev, state) =>
          report(state === "completed" || state === "cancelled" ? state : "interrupted"),
        );
        if (this.onDownloadRequest) {
          let decision: Promise<string | null> | string | null;
          try {
            decision = this.onDownloadRequest(info);
          } catch {
            item.cancel();
            return;
          }
          if (decision && typeof decision === "object" && "then" in decision) {
            // Async fallback: pause immediately so bytes do not finish before savePath is chosen.
            item.pause?.();
            void Promise.resolve(decision)
              .then((savePath) => {
                if (!savePath) {
                  return item.cancel();
                }
                item.setSavePath(savePath);
                return item.resume?.();
              })
              .catch(() => {
                item.cancel();
              });
          } else {
            // Synchronous save-path decision avoids Electron's fallback dialog and races.
            if (!decision) {
              item.cancel();
              return;
            }
            item.setSavePath(decision);
          }
        }

        report("progressing");
      },
    );
  }

  attachToWebContents(
    wc: {
      on(
        event: "certificate-error",
        listener: (
          event: Electron.Event,
          url: string,
          error: string,
          cert: Electron.Certificate,
          callback: (trust: boolean) => void,
        ) => void,
      ): void;
      on(event: "will-prevent-unload", listener: (event: Electron.Event) => void): void;
      on(
        event: "login",
        listener: (
          event: Electron.Event,
          request: Electron.AuthenticationResponseDetails,
          auth: Electron.AuthInfo,
          callback: (username?: string, password?: string) => void,
        ) => void,
      ): void;
      session?: Electron.Session;
      getURL?(): string;
    },
    komaId: string,
  ): void {
    if (!wc) {
      return;
    }
    this.webContentsToKoma.set(wc, komaId);
    if (wc.session) {
      this.attachToSession(wc.session);
    }

    // Never hide certificate errors.
    wc.on?.(
      "certificate-error",
      (
        _event: unknown,
        _url: string,
        _error: string,
        _cert: unknown,
        callback: (trust: boolean) => void,
      ) => {
        callback(false);
      },
    );

    wc.on?.("will-prevent-unload", (event: { preventDefault: () => void }) => {
      const url = typeof wc.getURL === "function" ? wc.getURL() : "";
      if (this.onBeforeUnload?.(komaId, url)) {
        event.preventDefault();
      }
    });

    wc.on?.(
      "login",
      async (
        event: { preventDefault: () => void },
        request: { url?: string },
        authInfo: {
          host?: string;
          port?: number;
          realm?: string;
          scheme?: string;
          isProxy?: boolean;
        },
        callback: (username?: string, password?: string) => void,
      ) => {
        event.preventDefault();
        if (!this.onAuthRequest) {
          callback();
          return;
        }
        const req: AuthPromptRequest = {
          komaId,
          url: request.url ?? "",
          host: authInfo.host ?? "",
          port: authInfo.port ?? 0,
          realm: authInfo.realm ?? "",
          scheme: authInfo.scheme ?? "",
          isProxy: Boolean(authInfo.isProxy),
        };
        let creds: AuthCredentials | null;
        try {
          creds = await this.onAuthRequest(req);
        } catch {
          creds = null;
        }
        if (creds) callback(creds.username, creds.password);
        else callback();
      },
    );
  }
}
