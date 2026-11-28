/** @type {import('next').NextConfig} */
const nextConfig = {
  output: "export",
  distDir: process.env.NODE_ENV === "production" ? ".next" : ".next-dev",
  basePath: process.env.NODE_ENV === "production" ? "/OBS-File-Sorter" : "",
  assetPrefix: process.env.NODE_ENV === "production" ? "/OBS-File-Sorter/" : "",
  images: { unoptimized: true },
};

export default nextConfig;
