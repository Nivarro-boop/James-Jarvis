import test from "node:test";
import assert from "node:assert/strict";
import {
  defaultGoogleAccess, googleClientError, googleReadAccess, googleRowStatus,
  googleServices, selectGoogleAccess,
} from "../src/workspaceAccess.ts";

test("Workspace starts read-only, enables optional services separately and preserves explicit writes", () => {
  const writes = googleServices.map(s => s.write).filter(Boolean);
  assert.deepEqual(defaultGoogleAccess, ["gmail", "calendar", "drive", "tasks", "contacts"]);
  assert.ok(writes.every(access => !googleReadAccess.includes(access)));
  const all = selectGoogleAccess([...defaultGoogleAccess, "files"], googleReadAccess, true);
  assert.equal(new Set(all).size, all.length);
  assert.ok(all.includes("chat_messages") && all.includes("coursework"));
  assert.deepEqual(selectGoogleAccess(all, googleReadAccess, false), ["files"]);
  assert.deepEqual(selectGoogleAccess(["files"], ["send"], false), ["files"]);
});

test("Workspace differentiates consent, partial approval, verified access and disabled APIs", () => {
  const service = googleServices.find(s => s.title === "Gmail");
  const status = { connected: true, configured: true, legacy: false, requested: ["gmail", "send"], grants: ["gmail"] };
  assert.deepEqual(googleRowStatus(service, status, []), { text: "Teilweise freigegeben", warning: true });
  const granted = { ...status, grants: ["gmail", "send"] };
  const error = { access: "gmail", ok: false, message: "API aktivieren" };
  assert.equal(googleRowStatus(service, granted, [error]).text, "API aktivieren");
  assert.doesNotMatch(googleRowStatus(service, granted, []).text, /Erreichbar/);
  assert.match(googleRowStatus(service, granted, [{ access: "gmail", ok: true, message: "Erreichbar" }]).text, /Erreichbar/);
  assert.equal(googleRowStatus(service, { ...status, legacy: true }, []), null);
  assert.equal(googleRowStatus(service, { ...status, connected: false }, []), null);
});

test("Reject unrelated and oversized files before reading an OAuth client", () => {
  for (const [name, size] of [["pass.p12", 200], ["blank.json", 0], ["large.json", 32769]]) {
    assert.ok(googleClientError({ name, size }));
  }
  assert.equal(googleClientError({ name: "Desktop.JSON", size: 32768 }), "");
});
