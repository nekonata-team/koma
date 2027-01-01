import { DESKTOP_IPC_CHANNEL } from "../../src/platform/contract.js";

export async function verifyOverviewGestures(ui: Electron.WebContents) {
  ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-overview");
  await ui.executeJavaScript(`(async () => {
    const layer = document.querySelector("#overview-layer");
    const waitFor = async (condition, label) => {
      const until = performance.now() + 3000;
      while (!condition()) {
        if (performance.now() > until) throw new Error("Overview timed out: " + label);
        await new Promise(resolve => setTimeout(resolve, 16));
      }
    };
    await waitFor(() => layer.style.getPropertyValue("--overview-t") === "1", "enter");
    const world = layer.querySelector(".overview-world");
    const card = world.querySelector(".overview-koma-card");
    const pointer = (target, type, button, clientX) =>
      target.dispatchEvent(new PointerEvent(type, { bubbles: true, button, clientX, clientY: 100 }));
    for (const [target, button] of [[layer, 0], [card, 2]]) {
      const before = world.style.transform;
      pointer(target, "pointerdown", button, 100);
      pointer(target, "pointermove", button, 120);
      pointer(target, "pointerup", button, 120);
      if (world.style.transform === before) throw new Error("Overview did not pan");
    }
    pointer(card, "pointerdown", 0, 100);
    pointer(card, "pointermove", 0, 160);
    const indicator = world.querySelector(".overview-drop-indicator");
    if (!card.isConnected || indicator.hidden) throw new Error("Overview rebuilt cards during drag");
    pointer(card, "pointercancel", 0, 160);
    if (!indicator.hidden) throw new Error("Overview retained cancelled drop");
    pointer(layer, "pointerdown", 0, 20);
    pointer(layer, "pointerup", 0, 20);
    await waitFor(() => layer.hidden, "exit on background click");
  })()`);
}
