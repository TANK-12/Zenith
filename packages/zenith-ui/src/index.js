// zenith-ui: one import defines the shell elements and hands out the pieces an app needs.
// Children are defined before <z-shell>, so the shell finds them ready when it starts.

import { ZRail } from "./rail.js";
import { ZHeader } from "./header.js";
import { ZPane } from "./pane.js";
import { ZDrawer } from "./drawer.js";
import { ZShell } from "./shell.js";

const ELEMENTS = [
  ["z-rail", ZRail],
  ["z-header", ZHeader],
  ["z-pane", ZPane],
  ["z-drawer", ZDrawer],
  ["z-shell", ZShell],
];

for (const [name, cls] of ELEMENTS) {
  if (!customElements.get(name)) customElements.define(name, cls);
}

export { ZDrawer, ZHeader, ZPane, ZRail, ZShell };
export { sampleWallpaper, Theme } from "./theme.js";
export {
  renderSettings,
  settingEntry,
  SETTINGS,
  Settings,
  useRegistry,
  valueLabel,
} from "./settings.js";
export { glyph, icon, ICONS, STATUS, statusChip } from "./icons.js";
export { appliedText, openChangeThis } from "./change.js";
export { openMenu } from "./menu.js";
export { roving } from "./roving.js";
export { hideTip, showTip } from "./tooltip.js";
export { QuietLine } from "./quiet.js";
export { PLACES } from "./rail.js";
