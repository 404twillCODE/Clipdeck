export const REPOSITORY = "https://github.com/404twillCODE/OBS-File-Sorter";
export const BASE_PATH = process.env.NODE_ENV === "production" ? "/OBS-File-Sorter" : "";
export const assetPath = (path: string) => `${BASE_PATH}/${path.replace(/^\//, "")}`;
export const DOWNLOAD_URL = assetPath("download/OBS-File-Sorter-Windows.zip");