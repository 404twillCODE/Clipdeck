"use client";

import { useState } from "react";

type Preset = "simple" | "clips" | "obs";
const presets: { id: Preset; label: string }[] = [
  { id: "simple", label: "Keep it simple" },
  { id: "clips", label: "Clips & sessions" },
  { id: "obs", label: "Vertical + replay" },
];

export default function RulePlayground() {
  const [preset, setPreset] = useState<Preset>("obs");
  const [filename, setFilename] = useState("Replay final round.mp4");
  const lower = filename.toLocaleLowerCase();
  const category = preset === "obs" && ["backtrack", "vertical"].some((word) => lower.includes(word))
    ? "Vertical clips"
    : preset !== "simple" && ["replay", "highlight", "clip"].some((word) => lower.includes(word))
      ? "Highlights"
      : "Recordings";

  return (
    <div className="playground">
      <div className="playground-top"><span className="micro">TRY A STARTER LAYOUT</span><span className="demo-label">Interactive example</span></div>
      <fieldset className="preset-options"><legend className="sr-only">Sorting layout</legend>
        {presets.map(({ id, label }) => (
          <label className={`preset-option ${preset === id ? "selected" : ""}`} key={id}>
            <input type="radio" name="preset" value={id} checked={preset === id} onChange={() => setPreset(id)} />
            {label}
          </label>
        ))}
      </fieldset>
      <label className="input-label" htmlFor="example-filename">A filename from your recorder</label>
      <div className="filename-input"><span aria-hidden="true">▷</span><input id="example-filename" value={filename} onChange={(event) => setFilename(event.target.value)} placeholder="Try a recording filename…" maxLength={180} autoComplete="off" spellCheck={false} /></div>
      <div className="example-output" aria-live="polite" aria-atomic="true">
        <span className="route-arrow" aria-hidden="true">↳</span>
        <div><span className="input-label">{filename.trim() ? "Matches this category" : "Enter a filename to try it"}</span><strong>{filename.trim() ? category : "Your library"}</strong><span className="folder-path">Library / {filename.trim() ? category : "…"} / date folder</span></div>
        <span className="match-pill">{filename.trim() ? "Matched" : "Example"}</span>
      </div>
      <p className="fine-print">This is a filename-only example. Your files stay on your computer. Change the real rules and destinations inside the app.</p>
    </div>
  );
}