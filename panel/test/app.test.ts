import { formatMoney, safetyLabel } from "../src/app.ts";

if (formatMoney(12.5) !== "$12.50") throw new Error("money formatting failed");
if (safetyLabel({ mode: "dry-run", paused: false, live_enabled: false }) !== "DRY-RUN · no live orders") throw new Error("dry-run safety label failed");
if (safetyLabel({ mode: "shadow", paused: true, live_enabled: false }) !== "PAUSED · no orders") throw new Error("pause safety label failed");
console.log("panel tests passed");
