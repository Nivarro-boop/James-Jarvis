// Läuft im James-Browser auf der fremden Seite. Rust hängt den Befehl als Argument an: `(...)({...})`.
// Das Skript sammelt nur Daten und führt einzelne Schritte aus. Ob ein Schritt erlaubt ist,
// entscheidet allein Rust (browser/guard.rs), bevor es diesen Befehl schickt.
(function (cmd) {
  "use strict";
  try {
    var doc = document;
    var ATTR = String(cmd.attr || "data-james-id");
    var viewH = window.innerHeight || doc.documentElement.clientHeight || 0;
    var SELECTOR =
      "a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox]," +
      "[role=radio],[role=tab],[role=option],[role=menuitem],[role=combobox],[role=switch]," +
      "[role=textbox],[role=searchbox],[contenteditable=''],[contenteditable=true],[onclick]";
    var MAX_ELEMENTS = 400;
    var FIELDS = "input,select,textarea,[role=combobox],[role=textbox],[role=searchbox],[contenteditable=''],[contenteditable=true]";

    function clip(value, max) {
      var text = value == null ? "" : String(value);
      text = text.replace(/\s+/g, " ").trim();
      return text.length > max ? text.slice(0, max) : text;
    }

    function shown(el) {
      var rect = el.getBoundingClientRect();
      if (rect.width < 1 || rect.height < 1) return false;
      var style = window.getComputedStyle(el);
      return style.visibility !== "hidden" && style.display !== "none" && Number(style.opacity) !== 0;
    }

    // -1 über dem sichtbaren Bereich, 0 sichtbar, 1 darunter.
    function position(el) {
      var rect = el.getBoundingClientRect();
      if (rect.bottom < 0) return -1;
      if (rect.top > viewH) return 1;
      return 0;
    }

    function inputType(el) {
      return el.tagName.toLowerCase() === "input" ? String(el.type || "text").toLowerCase() : "";
    }

    function textOf(el) {
      return clip(el.innerText || el.textContent || "", 300);
    }

    function labelOf(el) {
      var aria = el.getAttribute("aria-label");
      if (aria && aria.trim()) return clip(aria, 300);
      var ids = el.getAttribute("aria-labelledby");
      if (ids) {
        var named = ids.split(/\s+/).map(function (id) {
          var other = doc.getElementById(id);
          return other ? other.innerText || other.textContent || "" : "";
        }).join(" ");
        if (named.trim()) return clip(named, 300);
      }
      if (el.labels && el.labels.length) {
        var labels = Array.prototype.map.call(el.labels, function (label) {
          return label.innerText || label.textContent || "";
        }).join(" ");
        if (labels.trim()) return clip(labels, 300);
      }
      var tag = el.tagName.toLowerCase();
      var type = inputType(el);
      if (type === "submit" || type === "button" || type === "reset") return clip(el.value || type, 300);
      if (type === "image") return clip(el.getAttribute("alt") || "Bild", 300);
      if (tag === "input" || tag === "textarea" || tag === "select") {
        return clip(el.getAttribute("title") || "", 300);
      }
      var text = textOf(el);
      if (text) return text;
      var image = el.querySelector && el.querySelector("img[alt]");
      if (image && image.getAttribute("alt")) return clip(image.getAttribute("alt"), 300);
      return clip(el.getAttribute("title") || "", 300);
    }

    // Kandidaten in Dokumentreihenfolge. Versteckte Kästchen mit sichtbarem Label werden über das Label bedient.
    // Auf sehr großen Seiten gehen Elemente im sichtbaren Bereich vor, dann Eingabefelder (die Schutzregeln
    // brauchen sie), dann der Rest. Mit `keep` bleiben schon nummerierte Elemente immer dabei.
    function collect(keep) {
      var found = [];
      var seen = new Set();
      var all = doc.querySelectorAll(SELECTOR);
      for (var i = 0; i < all.length; i++) {
        var el = all[i];
        var target = el;
        var type = inputType(el);
        if (type === "hidden") continue;
        if (!shown(el)) {
          var label = el.labels && el.labels.length ? el.labels[0] : null;
          if ((type === "checkbox" || type === "radio") && label && shown(label)) target = label;
          else continue;
        }
        if (seen.has(target)) continue;
        seen.add(target);
        found.push({ el: el, target: target, index: found.length });
      }
      if (found.length <= MAX_ELEMENTS) return found;
      var numbered = 0;
      found.forEach(function (item) {
        var pos = position(item.target);
        if (keep && item.target.hasAttribute(ATTR)) {
          item.rank = 0;
          numbered++;
        } else if (pos === 0) item.rank = 1;
        else if (item.el.matches(FIELDS)) item.rank = 2;
        else item.rank = pos > 0 ? 3 : 4;
      });
      found.sort(function (a, b) { return a.rank - b.rank || a.index - b.index; });
      return found.slice(0, MAX_ELEMENTS + numbered).sort(function (a, b) { return a.index - b.index; });
    }

    function describe(found, id) {
      var el = found.el;
      var tag = el.tagName.toLowerCase();
      var type = inputType(el);
      var role = String(el.getAttribute("role") || "").toLowerCase();
      var info = {
        id: id,
        tag: tag,
        type: type,
        role: role,
        label: labelOf(el),
        name: clip(el.getAttribute("name"), 80),
        hid: clip(el.id, 80),
        autocomplete: clip(el.getAttribute("autocomplete"), 80).toLowerCase(),
        placeholder: clip(el.getAttribute("placeholder"), 120),
        disabled: !!(el.disabled || el.getAttribute("aria-disabled") === "true"),
        pos: position(found.target),
        editable: !!el.isContentEditable && tag !== "input" && tag !== "textarea"
      };
      if (tag === "a") info.href = clip(el.href, 300);
      if (type === "checkbox" || type === "radio") info.checked = !!el.checked;
      else if (role === "checkbox" || role === "radio" || role === "switch") {
        info.checked = el.getAttribute("aria-checked") === "true";
      }
      // Werte geheimer Felder verlassen die Seite nie, auch nicht Richtung Rust.
      var secret = type === "password" || /(^|\s)cc-|password|one-time-code/.test(info.autocomplete);
      if (!secret) {
        if (tag === "select") {
          var chosen = el.options[el.selectedIndex];
          info.value = chosen ? clip(chosen.text, 120) : "";
          info.options = Array.prototype.slice.call(el.options, 0, 30).map(function (option) {
            return clip(option.text, 60);
          });
        } else if (tag === "textarea" || (tag === "input" && ["checkbox", "radio", "submit", "button", "reset", "image", "file"].indexOf(type) < 0)) {
          info.value = clip(el.value, 120);
        }
      }
      return info;
    }

    function visibleText(max) {
      var parts = [];
      var length = 0;
      var checked = 0;
      var root = doc.body || doc.documentElement;
      var walker = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      var node;
      while ((node = walker.nextNode()) && length < max && checked < 6000) {
        var value = node.nodeValue;
        if (!value || !value.trim()) continue;
        var parent = node.parentElement;
        if (!parent) continue;
        var name = parent.tagName;
        if (name === "SCRIPT" || name === "STYLE" || name === "NOSCRIPT" || name === "TEMPLATE") continue;
        checked++;
        var rect = parent.getBoundingClientRect();
        if (rect.width < 1 || rect.height < 1 || rect.bottom < 0 || rect.top > viewH) continue;
        var style = window.getComputedStyle(parent);
        if (style.visibility === "hidden" || style.display === "none") continue;
        var text = value.replace(/\s+/g, " ").trim();
        parts.push(text);
        length += text.length + 1;
      }
      return parts.join(" ").slice(0, max);
    }

    function frames() {
      return Array.prototype.slice.call(doc.querySelectorAll("iframe"), 0, 50).map(function (frame) {
        return clip(frame.src || frame.getAttribute("src") || "", 300);
      }).filter(function (src) { return src.length > 0; });
    }

    function scroller() {
      return doc.scrollingElement || doc.documentElement;
    }

    function scan(renumber) {
      var list = collect(!renumber);
      if (renumber) {
        var old = doc.querySelectorAll("[" + ATTR + "]");
        for (var i = 0; i < old.length; i++) old[i].removeAttribute(ATTR);
      }
      var elements = [];
      for (var j = 0; j < list.length; j++) {
        var id;
        if (renumber) {
          // Rust gibt die erste freie Nummer vor: Eine alte Nummer trifft nie ein neues Element.
          id = (Number(cmd.first) || 1) + j;
          list[j].target.setAttribute(ATTR, String(id));
        } else {
          id = Number(list[j].target.getAttribute(ATTR)) || 0;
        }
        elements.push(describe(list[j], id));
      }
      var page = scroller();
      return {
        url: String(location.href),
        title: clip(doc.title, 200),
        ready: doc.readyState,
        text: visibleText(Number(cmd.maxText) || 4000),
        page_text: clip(doc.body ? doc.body.innerText : "", 30000),
        frames: frames(),
        elements: elements,
        scroll: { y: page.scrollTop, max: Math.max(0, page.scrollHeight - viewH), view: viewH }
      };
    }

    function find(id) {
      var target = doc.querySelector("[" + ATTR + '="' + Number(id) + '"]');
      if (!target) return null;
      var el = target.tagName.toLowerCase() === "label" && target.control ? target.control : target;
      return { el: el, target: target };
    }

    // Alles, woran die Schutzregeln ein Feld erkennen, muss noch so sein wie bei der Prüfung in Rust.
    function sameElement(info, expect) {
      return !!expect && ["tag", "type", "role", "label", "name", "hid", "autocomplete", "placeholder"].every(function (key) {
        return info[key] === expect[key];
      });
    }

    function press(target) {
      var options = { bubbles: true, cancelable: true, view: window };
      ["pointerdown", "mousedown", "pointerup", "mouseup"].forEach(function (name) {
        var Kind = name.indexOf("pointer") === 0 && window.PointerEvent ? PointerEvent : MouseEvent;
        target.dispatchEvent(new Kind(name, options));
      });
      target.click();
    }

    function fill(el, text) {
      var tag = el.tagName.toLowerCase();
      if (tag === "select") {
        var wanted = String(text).trim().toLowerCase();
        var options = el.options;
        var pick = -1;
        for (var i = 0; i < options.length && pick < 0; i++) {
          if (options[i].text.trim().toLowerCase() === wanted || String(options[i].value).toLowerCase() === wanted) pick = i;
        }
        for (var k = 0; k < options.length && pick < 0; k++) {
          if (options[k].text.toLowerCase().indexOf(wanted) >= 0) pick = k;
        }
        if (pick < 0) return { ok: false, reason: "option" };
        el.selectedIndex = pick;
      } else if (el.isContentEditable && tag !== "input" && tag !== "textarea") {
        el.textContent = String(text);
      } else if (tag !== "input" && tag !== "textarea") {
        return { ok: false, reason: "field" };
      } else {
        var proto = tag === "textarea" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        var setter = Object.getOwnPropertyDescriptor(proto, "value").set;
        setter.call(el, String(text));
      }
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return { ok: true };
    }

    switch (cmd.op) {
      case "scan":
        return scan(!!cmd.renumber);
      case "state":
        return { ready: doc.readyState, url: String(location.href) };
      case "scroll": {
        var page = scroller();
        var step = Math.max(200, viewH * 0.8);
        if (cmd.direction === "up") window.scrollBy(0, -step);
        else if (cmd.direction === "top") window.scrollTo(0, 0);
        else if (cmd.direction === "bottom") window.scrollTo(0, page.scrollHeight);
        else window.scrollBy(0, step);
        return { ok: true };
      }
      case "click":
      case "focus":
      case "fill": {
        var found = find(cmd.id);
        if (!found) return { ok: false, reason: "missing" };
        var info = describe(found, Number(cmd.id));
        if (!sameElement(info, cmd.expect)) return { ok: false, reason: "changed" };
        if (info.disabled) return { ok: false, reason: "disabled" };
        found.target.scrollIntoView({ block: "center", inline: "nearest" });
        if (cmd.op === "click") {
          press(found.target);
          return { ok: true };
        }
        found.el.focus();
        // Rust prüft das Feld nach dem Fokus noch einmal und schickt erst dann den Text.
        if (cmd.op === "focus") return { ok: true };
        return fill(found.el, cmd.text);
      }
      default:
        return { error: "unknown op" };
    }
  } catch (error) {
    return { error: String(error && error.message ? error.message : error) };
  }
})
