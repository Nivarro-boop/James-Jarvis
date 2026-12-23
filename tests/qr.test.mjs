import test from "node:test";
import assert from "node:assert/strict";
import { makeLinkCode } from "../src/qrLogic.ts";
import { qrArgument } from "../src/composerCommands.ts";
import { appCommand } from "../src/voiceLogic.ts";

test("QR-Aufträge bleiben auch mit fehlerhaften Eingaben lokal", () => {
  assert.equal(qrArgument(" /QR "), "");
  assert.equal(qrArgument("/qr  https://example.org/pass?sig=A%2Fb+Q"), "https://example.org/pass?sig=A%2Fb+Q");
  assert.equal(qrArgument("/qr a\nb"), "a\nb");
  for (const other of ["/qr/test", "/qrcode", "Frage zu /qr"]) assert.equal(qrArgument(other), null);
  assert.equal(appCommand("Hey James, QR-Code erstellen!"), "qr");
});

test("QR-Code enthält die kodierte URL samt Parametern", () => {
  const result = makeLinkCode("https://example.org/Grüße?a=1&b=%2F");
  assert.equal(result.host, "example.org");
  assert.match(result.image, /^data:image\/gif;base64,/);
  assert.deepEqual(result, makeLinkCode("https://example.org/Gr%C3%BC%C3%9Fe?a=1&b=%2F"));
  assert.notEqual(result.image, makeLinkCode("https://example.org/Grüße?a=2&b=%2F").image);
});

test("QR-Code lehnt unsichere, mehrzeilige und überlange Eingaben ab", () => {
  for (const input of ["", "http://example.org", "file:///test", "javascript:void(0)", "https://user:pass@example.org",
    "https://test.de/\nabc", "https://test.de/" + "a".repeat(2000)]) assert.throws(() => makeLinkCode(input));
});
