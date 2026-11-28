import Image from "next/image";
import RulePlayground from "../components/RulePlayground";
import { assetPath, DOWNLOAD_URL, REPOSITORY } from "../lib/paths";

const features = [
  { number: "01", title: "Two folders. A fresh start.", text: "Choose where recordings arrive and where your library should live. Quick setup builds the category folders for you.", icon: "folder" },
  { number: "02", title: "Your filenames make the rules.", text: "Keep everything together, or separate highlights, vertical clips, and full sessions. Start with a preset, then make it yours.", icon: "rules" },
  { number: "03", title: "Review. Then organize.", text: "See each file’s category and destination before you copy or move it. Existing destination videos are never overwritten.", icon: "check" },
];
const faqs = [
  { question: "How do I start?", answer: "Download the Windows ZIP and extract the entire folder. Open OBS File Sorter.exe, choose your recording folder and a separate library folder, then pick a starter layout. Choose Save & preview to see your files before sorting." },
  { question: "Will it move or delete my originals?", answer: "Quick setup starts in copy mode and keeps original filenames. Nothing is copied or moved until you choose the highlighted action after reviewing. You can switch to move mode later. Cleanup is optional and starts off." },
  { question: "Does it sort automatically?", answer: "Sorting starts when you choose the action in the app, or press F9/F14 for a five-second delay using saved settings. It does not continuously sort new arrivals. Recent or changing recordings are skipped so they can finish." },
  { question: "What files can I organize?", answer: "MP4, MKV, MOV, WEBM, M4V, AVI, and TS. Rules match filenames, not video contents or orientation. Only files directly inside your source folder are checked; subfolders stay untouched." },
  { question: "Do I need OBS, Python, or .NET installed?", answer: "No separate Python or .NET installation is needed for this Windows download; both runtimes are included. The sorter works with files from OBS and other recorders. Optional short-recording cleanup needs ffprobe from FFmpeg, which is not included." },
  { question: "Where are my settings and recordings stored?", answer: "Your videos stay in the folders you choose. Settings and logs are local under %APPDATA%\\OBS File Sorter. The website’s filename example does not upload your files or connect to the desktop app." },
  { question: "Why do copies appear again when I review?", answer: "Copy mode leaves the source files in place. Reviewing the same source finds them again, and sorting again makes additional copies. Switch to move mode if you want processed files removed from the source folder." },
  { question: "Does it work on Mac or Linux?", answer: "This download is for Windows 10/11 on x64 computers. Mac and Linux builds are not available." },
];

function Mark() {
  return <svg width="34" height="34" viewBox="0 0 64 64" fill="none" aria-hidden="true"><rect width="64" height="64" rx="13" fill="#9b8afb"/><path d="M16 16L35 28L16 40V16ZM40 17H51V23H40V17ZM40 29H51V35H40V29ZM16 47H51V52H16V47Z" fill="white"/></svg>;
}
function Arrow() { return <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true"><path d="M12 3v13m-5-5 5 5 5-5M5 18v3h14v-3"/></svg>; }
function FeatureIcon({ kind }: { kind: string }) {
  return <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">{kind === "folder" ? <path d="M3 7V5h6l2 2h10v13H3V7Z"/> : kind === "rules" ? <><path d="M3 5h18M3 12h18M3 19h18"/><circle cx="8" cy="5" r="2" fill="currentColor"/><circle cx="16" cy="12" r="2" fill="currentColor"/><circle cx="10" cy="19" r="2" fill="currentColor"/></> : <><rect x="3" y="3" width="18" height="18" rx="4"/><path d="m7 12 3 3 7-7"/></>}</svg>;
}

export default function HomePage() {
  return <>
    <a className="skip-link" href="#main">Skip to content</a>
    <header className="site-header"><nav className="container navigation" aria-label="Main navigation">
      <a href="#" className="brand" aria-label="OBS File Sorter home"><Mark/><span>OBS File Sorter</span></a>
      <div className="nav-links"><a href="#how-it-works">How it works</a><a href="#your-rules">Your rules</a><a href="#help">Help</a></div>
      <a className="button button-small" href={DOWNLOAD_URL} download><Arrow/> Download <span className="nav-platform">for Windows</span></a>
    </nav></header>
    <main id="main">
      <section className="hero container">
        <div className="hero-copy"><span className="eyebrow"><span className="status-dot"/> BUILT FOR YOUR RECORDING WORKFLOW</span>
          <h1>Your recordings.<br/><span>Finally organized.</span></h1>
          <p className="hero-description">Keep the highlights. Find the full sessions.<br className="desktop-break"/> Give every recording a place, with rules that fit you.</p>
          <div className="hero-actions"><a href={DOWNLOAD_URL} download className="button button-primary"><Arrow/>Download for Windows</a><a href="#how-it-works" className="text-link">See how it works <span aria-hidden="true">↗</span></a></div>
          <p className="download-meta">Windows 10 / 11 · x64 · Portable ZIP</p>
          <div className="hero-facts"><span><span aria-hidden="true">✓</span> Free to download</span><span><span aria-hidden="true">✓</span> Files stay local</span><span><span aria-hidden="true">✓</span> Review before sorting</span></div>
        </div>
        <div className="hero-visual"><div className="visual-topline"><span className="micro">A LITTLE ORDER. A LOT MORE ROOM.</span><span className="visual-label">WINDOWS APP</span></div>
          <div className="app-preview"><Image src={assetPath("media/workspace.png")} alt="OBS File Sorter workspace showing example recordings, their categories, and the action to organize them." width={1280} height={820} priority sizes="(max-width: 900px) 100vw, 720px"/></div>
          <div className="visual-caption"><span className="caption-dot"/> The actual app, with example recordings.<span>Made for your library.</span></div>
        </div>
      </section>
      <div className="format-band"><div className="container"><span>YOUR RECORDER. YOUR FILES.</span><div>MP4 <i/> MKV <i/> MOV <i/> WEBM <i/> M4V <i/> AVI <i/> TS</div><span>Works with OBS and other recorders</span></div></div>
      <section className="section container" id="how-it-works"><div className="section-heading"><div><span className="eyebrow">A SIMPLE START</span><h2>From recording folder<br/>to a library you can use.</h2></div><p>No folder maze to configure.<br/>No need to invent your rules from scratch.</p></div>
        <div className="feature-grid">{features.map((feature) => <article className="feature" key={feature.number}><div className="feature-top"><FeatureIcon kind={feature.icon}/><span>{feature.number}</span></div><h3>{feature.title}</h3><p>{feature.text}</p></article>)}</div>
        <div className="setup-strip"><div><span className="micro">GUIDED SETUP, BUILT IN</span><p>Choose your folders. Pick a layout.<br/><strong>Preview your files before anything changes.</strong></p></div><div className="setup-flow"><span>01 <b>Folders</b></span><i aria-hidden="true">→</i><span>02 <b>Rules</b></span><i aria-hidden="true">→</i><span>03 <b>Review</b></span></div></div>
      </section>
      <section className="rules-section" id="your-rules"><div className="container rules-layout"><div className="rules-copy"><span className="eyebrow">YOUR FILES DON’T ALL LOOK THE SAME</span><h2>So your rules<br/>shouldn’t have to.</h2><p>Start with one category, split clips from sessions, or keep vertical and replay recordings separate.</p><p>Then choose your own keywords and destinations. The first matching rule wins.</p><a href={DOWNLOAD_URL} download className="text-link">Make room for your workflow <span aria-hidden="true">↗</span></a><div className="quiet-note"><span aria-hidden="true">↳</span> Keep original names. Add date folders. Copy or move. You choose.</div></div><RulePlayground/></div></section>
      <section className="section container" id="inside"><div className="section-heading"><div><span className="eyebrow">LESS GUESSING</span><h2>Know where each clip goes.</h2></div><p>Examples when you set up.<br/>Real destinations when you review.</p></div><div className="screenshot-grid"><figure><div className="screenshot-frame"><Image src={assetPath("media/presets.png")} alt="The setup assistant offers three starter layouts and shows how example filenames match their categories." width={1280} height={820} sizes="(max-width: 700px) 100vw, 600px"/></div><figcaption><strong>A starting point that makes sense.</strong><span>Pick a preset and try your keywords.</span></figcaption></figure><figure><div className="screenshot-frame"><Image src={assetPath("media/rule-editor.png")} alt="The guided rule editor explains category names, keywords, destinations, and provides a live filename test." width={1280} height={820} sizes="(max-width: 700px) 100vw, 600px"/></div><figcaption><strong>Your next rule, without the guesswork.</strong><span>A name, a match, and a destination.</span></figcaption></figure></div></section>
      <section className="help-section container" id="help"><div><span className="eyebrow">GOOD TO KNOW</span><h2>A few answers<br/>before you start.</h2><a className="text-link" href={`${REPOSITORY}/issues`}>Have another question? <span aria-hidden="true">↗</span></a></div><div className="faq-list">{faqs.map((faq) => <details key={faq.question}><summary>{faq.question}<span aria-hidden="true">+</span></summary><p>{faq.answer}</p></details>)}</div></section>
      <section className="download-section container" id="download"><div className="download-panel"><div><span className="eyebrow">READY FOR YOUR NEXT RECORDING</span><h2>A cleaner library<br/>starts with two folders.</h2><p>Download. Extract the whole ZIP. Open <strong>OBS File Sorter.exe</strong>.</p><p className="fine-print">Windows x64. Python and .NET are bundled. Keep the app’s accompanying folders together.</p></div><div className="download-panel-action"><a href={DOWNLOAD_URL} download className="button button-primary"><Arrow/>Download for Windows</a><span>Portable ZIP · no separate runtime setup</span><a href={assetPath("download/SHA256.txt")} className="checksum">Download checksum</a></div></div></section>
    </main>
    <footer className="site-footer container"><a href="#" className="brand"><Mark/><span>OBS File Sorter</span></a><p>A place for every recording.</p><div><a href={REPOSITORY}>Source on GitHub ↗</a><a href={`${REPOSITORY}/releases`}>Previous releases ↗</a></div></footer>
  </>;
}