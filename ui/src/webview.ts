import { CockpitPatch, GaugeSnapshot, mountCockpit } from "./cockpit";

declare function acquireVsCodeApi(): { postMessage: (msg: unknown) => void };

const vscode = acquireVsCodeApi();
const root = document.getElementById("root")!;

const cockpit = mountCockpit(root, {
  mode: "panel",
  onRefresh: async () => {
    vscode.postMessage({ type: "refresh" });
  },
  onApply: async (patch: CockpitPatch) => {
    vscode.postMessage({ type: "apply", patch });
  },
});

window.addEventListener("message", (event: MessageEvent) => {
  const msg = event.data;
  if (!msg || typeof msg !== "object") return;
  if (msg.type === "snapshot") {
    cockpit.render(msg.snapshot as GaugeSnapshot | null, msg.error ?? null);
  }
});

vscode.postMessage({ type: "ready" });
