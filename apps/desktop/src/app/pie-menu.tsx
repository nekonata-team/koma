import { render } from "preact";
import { useCallback, useEffect, useState } from "preact/hooks";
import { PieMenu } from "../features/pie-menu/PieMenu.ui.js";
import type {
  KomaPieMenuApi,
  PieMenuCancelReason,
  PieMenuOpenPayload,
} from "../platform/contract.js";

declare global {
  interface Window {
    komaPieMenu?: KomaPieMenuApi;
  }
}

function PieMenuApp({ bridge }: { bridge: KomaPieMenuApi }) {
  const [payload, setPayload] = useState<PieMenuOpenPayload | null>(null);

  useEffect(() => {
    const offOpen = bridge.onOpen((next) => setPayload(next));
    const offClose = bridge.onClose(() => setPayload(null));
    return () => {
      offOpen();
      offClose();
    };
  }, [bridge]);

  const onPick = useCallback(
    (requestId: number, keyPath: string) => {
      void bridge.pick(requestId, keyPath);
    },
    [bridge],
  );

  const onCancel = useCallback(
    (requestId: number, reason: PieMenuCancelReason) => {
      void bridge.cancel(requestId, reason);
    },
    [bridge],
  );

  const onCloseLocal = useCallback(() => {
    setPayload(null);
  }, []);

  return (
    <PieMenu payload={payload} onPick={onPick} onCancel={onCancel} onCloseLocal={onCloseLocal} />
  );
}

function mountPieMenu(): void {
  const root = document.getElementById("pie-menu-root");
  const bridge = window.komaPieMenu;
  if (!root || !bridge) return;
  render(<PieMenuApp bridge={bridge} />, root);
}

if (document.readyState === "loading") {
  window.addEventListener("DOMContentLoaded", mountPieMenu, { once: true });
} else {
  mountPieMenu();
}
