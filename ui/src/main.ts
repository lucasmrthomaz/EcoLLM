import { App, applyDocumentTheme, applyHostStyleVariables } from "@modelcontextprotocol/ext-apps";
import { CockpitPatch, GaugeSnapshot, mountCockpit } from "./cockpit";

const app = new App({ name: "EcoLLM Quota Gauge", version: "0.3.0" });
const root = document.getElementById("root")!;

async function callGaugeData(args: Record<string, unknown>): Promise<GaugeSnapshot | undefined> {
  const res: any = await app.callServerTool({ name: "ecollm_gauge_data", arguments: args });
  return (res?.structuredContent ?? null) as GaugeSnapshot | undefined;
}

const cockpit = mountCockpit(root, {
  mode: "mcp-chip",
  onRefresh: async () => callGaugeData({}),
  onApply: async (patch: CockpitPatch) => callGaugeData(patch as Record<string, unknown>),
});

app.ontoolresult = (result: any) => {
  const snap = (result?.structuredContent ?? null) as GaugeSnapshot | null;
  if (snap) cockpit.render(snap, null);
};

app.onhostcontextchanged = (ctx: any) => {
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
};

app.connect().then(() => {
  const ctx: any = app.getHostContext?.();
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
  void callGaugeData({}).then((snap) => {
    if (snap) cockpit.render(snap, null);
  });
});
