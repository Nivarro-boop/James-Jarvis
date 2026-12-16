const repo = "Nivarro-boop/James-Jarvis";
export const releasesPage = `https://github.com/${repo}/releases/latest`;
export const releaseApi = `https://api.github.com/repos/${repo}/releases/latest`;

function versionParts(version: string) {
  if (!/^\d{1,8}\.\d{1,8}\.\d{1,8}$/.test(version)) throw new Error("Unbekannte Version");
  return version.split(".").map(Number);
}

export function availableUpdate(current: string, data: unknown) {
  const release = data as { tag_name?: string; draft?: boolean; prerelease?: boolean; assets?: unknown[] };
  if (release?.draft !== false || release.prerelease !== false || typeof release.tag_name !== "string"
    || !release.tag_name.startsWith("B")) throw new Error("Keine stabile Version");
  const tag = release.tag_name;
  const installed = versionParts(current);
  const latest = versionParts(tag.slice(1));
  const difference = latest.findIndex((part, i) => part !== installed[i]);
  if (difference < 0 || latest[difference] < installed[difference]) return null;

  // Die Zieladresse wird ausschließlich aus dem festen Projekt und der geprüften Version gebildet.
  const name = `James_${tag}_x64-setup.exe`;
  const url = `https://github.com/${repo}/releases/download/${tag}/${name}`;
  const asset = release.assets?.find(item => {
    const file = item as Record<string, unknown>;
    return file?.name === name && file.state === "uploaded" && file.browser_download_url === url
      && typeof file.size === "number" && file.size > 0;
  });
  if (!asset) throw new Error("Installer fehlt");
  return { tag, url };
}
