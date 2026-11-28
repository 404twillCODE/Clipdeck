import type { Metadata, Viewport } from "next";
import "./globals.css";
import { assetPath } from "../lib/paths";

export const viewport: Viewport = { width: "device-width", initialScale: 1, themeColor: "#111217" };
export const metadata: Metadata = {
  title: "OBS File Sorter — Your recordings, organized",
  description: "Organize recordings with guided setup, custom filename rules, and a review before sorting. Free Windows app. Copy or move files into a library that fits you.",
  icons: { icon: assetPath("icon.svg") },
  openGraph: { title: "OBS File Sorter", description: "Two folders. Your own rules. Review every recording before you organize it.", type: "website", images: [{ url: "https://404twillcode.github.io/OBS-File-Sorter/media/workspace.png", width: 1280, height: 820, alt: "OBS File Sorter desktop workspace with example recordings" }] },
};
export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return <html lang="en"><body>{children}</body></html>;
}