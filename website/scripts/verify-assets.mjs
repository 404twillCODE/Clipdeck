import { existsSync, readFileSync, statSync } from "node:fs";
import { createHash } from "node:crypto";

const zip = "public/download/OBS-File-Sorter-Windows.zip";
const required = [zip, "public/download/SHA256.txt", "public/media/workspace.png", "public/media/presets.png", "public/media/rule-editor.png", "public/icon.svg"];
for (const file of required) {
  if (!existsSync(file)) throw new Error(`Missing website asset: ${file}. Run windows/prepare-website.ps1 from the repository root first.`);
}
const bytes = readFileSync(zip);
if (statSync(zip).size < 1_000_000 || bytes.readUInt32LE(0) !== 0x04034b50) throw new Error("The Windows download is not a valid app ZIP.");
const digest = createHash("sha256").update(bytes).digest("hex");
if (!readFileSync("public/download/SHA256.txt", "utf8").startsWith(digest)) throw new Error("The download checksum does not match the ZIP.");
console.log(`Verified current Windows download (${(bytes.length / 1024 / 1024).toFixed(1)} MiB), checksum, and screenshots.`);
