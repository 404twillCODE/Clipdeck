import { access } from "node:fs/promises";
for (const file of ["icon.svg", "media/workspace.png", "media/presets.png", "media/rule-editor.png"]) await access("public/" + file);
