import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { availableUpdate, releaseApi } from "../src/updateLogic.ts";

function release(tag) {
  const name = `James_${tag}_x64-setup.exe`;
  return { tag_name: tag, draft: false, prerelease: false, assets: [{ name, state: "uploaded", size: 10,
    browser_download_url: `https://github.com/Nivarro-boop/James-Jarvis/releases/download/${tag}/${name}` }] };
}

test("Windows-Update vergleicht Versionsnummern numerisch und verhindert Downgrades", () => {
  for (const tag of ["B1.1.2", "B1.1.1", "B1.0.99", "B0.9.9"]) assert.equal(availableUpdate("1.1.2", release(tag)), null);
  for (const tag of ["B1.1.10", "B1.2.0", "B2.0.0"]) {
    const data = release(tag);
    assert.deepEqual(availableUpdate("1.1.2", data), { tag, url: data.assets[0].browser_download_url });
  }
});

test("Updates akzeptieren nur veröffentlichte Windows-Installer aus dem James-Projekt", () => {
  const data = release("B1.2.0");
  for (const patch of [{ draft: true }, { prerelease: true }, { assets: [] }, { tag_name: "B1.2.0/../x" }])
    assert.throws(() => availableUpdate("1.1.2", { ...data, ...patch }));
  for (const patch of [{ size: 0 }, { state: "open" }, { browser_download_url: "https://example.org/setup.exe" }])
    assert.throws(() => availableUpdate("1.1.2", { ...data, assets: [{ ...data.assets[0], ...patch }] }));
});

test("App, Installer und Rust haben dieselbe Version und die Abfrage ist in der CSP erlaubt", () => {
  const read = path => readFileSync(new URL("../" + path, import.meta.url), "utf8");
  const config = JSON.parse(read("src-tauri/tauri.conf.json"));
  assert.equal(config.version, JSON.parse(read("package.json")).version);
  assert.equal(config.version, read("src-tauri/Cargo.toml").match(/^version = "([^"]+)"/m)[1]);
  assert.ok(config.app.security.csp.split(";").find(rule => rule.trim().startsWith("connect-src ")).split(" ").includes(releaseApi));
});
