#include "html.hpp"

#include <algorithm>
#include <cstring>
#include <set>
#include <sstream>

#include "util.hpp"

namespace james {

namespace {

void append_utf8(std::string& out, unsigned code) {
  if (code < 0x80) {
    out += static_cast<char>(code);
  } else if (code < 0x800) {
    out += static_cast<char>(0xC0 | (code >> 6));
    out += static_cast<char>(0x80 | (code & 0x3F));
  } else if (code < 0x10000) {
    out += static_cast<char>(0xE0 | (code >> 12));
    out += static_cast<char>(0x80 | ((code >> 6) & 0x3F));
    out += static_cast<char>(0x80 | (code & 0x3F));
  } else {
    out += static_cast<char>(0xF0 | (code >> 18));
    out += static_cast<char>(0x80 | ((code >> 12) & 0x3F));
    out += static_cast<char>(0x80 | ((code >> 6) & 0x3F));
    out += static_cast<char>(0x80 | (code & 0x3F));
  }
}

bool entity(const std::string& name, std::string& out) {
  if (name == "amp") return out += '&', true;
  if (name == "lt") return out += '<', true;
  if (name == "gt") return out += '>', true;
  if (name == "quot") return out += '"', true;
  if (name == "apos") return out += '\'', true;
  if (name == "nbsp") return out += ' ', true;
  if (name.size() < 2 || name[0] != '#') return false;
  unsigned long code = 0;
  try {
    size_t used = 0;
    bool hex = name[1] == 'x' || name[1] == 'X';
    std::string digits = name.substr(hex ? 2 : 1);
    if (digits.empty()) return false;
    code = std::stoul(digits, &used, hex ? 16 : 10);
    if (used != digits.size()) return false;
  } catch (...) {
    return false;
  }
  if (code > 0x10FFFF || (code >= 0xD800 && code <= 0xDFFF)) return false;
  if ((code < 0x20 && code != '\n') || (code >= 0x7F && code < 0xA0)) return false;
  append_utf8(out, static_cast<unsigned>(code));
  return true;
}

const std::set<std::string> kBlock{"p",      "div",     "br",     "li",     "ul",   "ol",   "h1",         "h2",
                                   "h3",     "h4",      "h5",     "h6",     "tr",   "table", "section",   "article",
                                   "header", "footer",  "nav",    "main",   "aside", "blockquote", "pre", "hr",
                                   "form",   "dt",      "dd",     "figure"};
const std::set<std::string> kSkip{"script", "style", "noscript", "template", "svg", "head"};

std::string tidy(const std::string& text) {
  std::istringstream stream(decode_entities(text));
  std::vector<std::string> lines;
  bool blank = false;
  std::string line;
  while (std::getline(stream, line)) {
    auto trimmed = collapse_spaces(line);
    if (trimmed.empty()) {
      if (!blank && !lines.empty()) {
        lines.emplace_back();
        blank = true;
      }
    } else {
      lines.push_back(trimmed);
      blank = false;
    }
  }
  std::string out;
  for (size_t i = 0; i < lines.size(); ++i) out += (i ? "\n" : "") + lines[i];
  return trim(out);
}

std::optional<std::string> attribute(const std::string& tag, const std::string& name) {
  std::string key = name + "=\"";
  auto start = tag.find(key);
  if (start == std::string::npos) return std::nullopt;
  start += key.size();
  auto end = tag.find('"', start);
  if (end == std::string::npos) return std::nullopt;
  return decode_entities(tag.substr(start, end - start));
}

/// Zerlegt eine Adresse grob in Schema, Server und Rest.
struct Url {
  std::string scheme, host, path, query;
  bool userinfo = false;
};

std::optional<Url> parse_url(const std::string& text) {
  auto colon = text.find("://");
  if (colon == std::string::npos || colon == 0) return std::nullopt;
  Url url;
  url.scheme = to_lower_ascii(text.substr(0, colon));
  auto rest = text.substr(colon + 3);
  auto end = rest.find_first_of("/?#");
  auto authority = rest.substr(0, end);
  url.userinfo = authority.find('@') != std::string::npos;
  url.host = to_lower_ascii(authority);
  if (auto port = url.host.rfind(':'); port != std::string::npos && url.host.find(']') == std::string::npos)
    url.host = url.host.substr(0, port);
  if (end != std::string::npos) {
    auto tail = rest.substr(end);
    auto hash = tail.find('#');
    if (hash != std::string::npos) tail = tail.substr(0, hash);
    auto q = tail.find('?');
    url.path = tail.substr(0, q);
    if (q != std::string::npos) url.query = tail.substr(q + 1);
  }
  if (url.host.empty() || has_control(text) || text.find(' ') != std::string::npos) return std::nullopt;
  return url;
}

}  // namespace

std::string decode_entities(const std::string& text) {
  std::string out;
  out.reserve(text.size());
  size_t i = 0;
  while (i < text.size()) {
    auto amp = text.find('&', i);
    if (amp == std::string::npos) {
      out.append(text, i, std::string::npos);
      break;
    }
    out.append(text, i, amp - i);
    auto semi = text.find(';', amp);
    if (semi != std::string::npos && semi - amp <= 10 && entity(text.substr(amp + 1, semi - amp - 1), out)) {
      i = semi + 1;
    } else {
      out += '&';
      i = amp + 1;
    }
  }
  return out;
}

std::string html_to_text(const std::string& html) {
  // ASCII-Kleinschreibung behält jede Byte-Position bei.
  std::string lower = to_lower_ascii(html);
  std::string out;
  size_t i = 0;
  while (i < html.size()) {
    auto open = html.find('<', i);
    if (open == std::string::npos) {
      out.append(html, i, std::string::npos);
      break;
    }
    out.append(html, i, open - i);
    if (lower.compare(open, 4, "<!--") == 0) {
      auto end = lower.find("-->", open + 4);
      i = end == std::string::npos ? html.size() : end + 3;
      continue;
    }
    auto close = html.find('>', open);
    if (close == std::string::npos) break;
    std::string inner = lower.substr(open + 1, close - open - 1);
    bool closing = !inner.empty() && inner[0] == '/';
    size_t name_start = inner.find_first_not_of('/');
    std::string name;
    if (name_start != std::string::npos) {
      auto name_end = inner.find_first_of(" \t\r\n/", name_start);
      name = inner.substr(name_start, name_end == std::string::npos ? std::string::npos : name_end - name_start);
    }
    i = close + 1;
    if (!closing && kSkip.count(name)) {
      auto found = lower.find("</" + name, i);
      if (found != std::string::npos) {
        auto gt = html.find('>', found);
        i = gt == std::string::npos ? html.size() : gt + 1;
      } else if (name != "head") {
        i = html.size();
      }
      continue;
    }
    out += kBlock.count(name) ? '\n' : ' ';
  }
  return tidy(out);
}

std::string percent_decode(const std::string& text) {
  std::string out;
  for (size_t i = 0; i < text.size(); ++i) {
    if (text[i] == '%' && i + 2 < text.size() && isxdigit(static_cast<unsigned char>(text[i + 1])) &&
        isxdigit(static_cast<unsigned char>(text[i + 2]))) {
      out += static_cast<char>(std::stoi(text.substr(i + 1, 2), nullptr, 16));
      i += 2;
    } else if (text[i] == '+') {
      out += ' ';
    } else {
      out += text[i];
    }
  }
  return out;
}

std::optional<std::string> unwrap_redirect(const std::string& href) {
  std::string absolute = starts_with(href, "//") ? "https:" + href : href;
  auto parsed = parse_url(absolute);
  if (!parsed) return std::nullopt;
  std::string target = absolute;
  if (parsed->host == "duckduckgo.com" && parsed->path == "/l/") {
    std::optional<std::string> found;
    std::istringstream pairs(parsed->query);
    std::string pair;
    while (std::getline(pairs, pair, '&'))
      if (starts_with(pair, "uddg=")) found = percent_decode(pair.substr(5));
    if (!found) return std::nullopt;
    target = *found;
  }
  auto checked = parse_url(target);
  if (!checked || (checked->scheme != "http" && checked->scheme != "https")) return std::nullopt;
  return target;
}

std::vector<SearchHit> parse_search(const std::string& html, size_t limit) {
  const std::string marker = "class=\"result__a\"";
  std::vector<size_t> positions;
  for (auto pos = html.find(marker); pos != std::string::npos; pos = html.find(marker, pos + 1)) positions.push_back(pos);
  std::vector<SearchHit> hits;
  for (size_t n = 0; n < positions.size() && hits.size() < limit; ++n) {
    size_t pos = positions[n];
    auto tag_start = html.rfind('<', pos);
    auto tag_end = html.find('>', pos);
    if (tag_start == std::string::npos || tag_end == std::string::npos) continue;
    auto href = attribute(html.substr(tag_start, tag_end - tag_start), "href");
    if (!href) continue;
    auto url = unwrap_redirect(*href);
    if (!url || std::any_of(hits.begin(), hits.end(), [&](const SearchHit& h) { return h.url == *url; })) continue;
    auto title_end = html.find("</a>", tag_end);
    if (title_end == std::string::npos) title_end = html.size();
    auto title = html_to_text(html.substr(tag_end + 1, title_end - tag_end - 1));
    size_t region_end = n + 1 < positions.size() ? positions[n + 1] : html.size();
    std::string snippet;
    if (title_end < region_end) {
      auto region = html.substr(title_end, region_end - title_end);
      auto s = region.find("class=\"result__snippet\"");
      if (s != std::string::npos) {
        auto open = region.find('>', s);
        auto close = open == std::string::npos ? std::string::npos : region.find("</a>", open);
        if (close != std::string::npos) snippet = html_to_text(region.substr(open + 1, close - open - 1));
      }
    }
    if (!title.empty()) hits.push_back({title, *url, snippet});
  }
  return hits;
}

bool safe_browser_url(const std::string& url) {
  auto parsed = parse_url(url);
  return parsed && (parsed->scheme == "http" || parsed->scheme == "https") && !parsed->userinfo && url.size() <= 4000;
}

}  // namespace james
