#include "security.hpp"

#include <cmath>
#include <set>

#include "util.hpp"

namespace james {

static const char* kPermissionNames[] = {"web",   "pc",          "music",        "notes",      "business",
                                         "memory", "google_read", "google_write", "connectors", "shell"};

json default_permissions() {
  return {{"web", true},    {"pc", true},          {"music", true},         {"notes", true},      {"business", true},
          {"memory", true}, {"google_read", true}, {"google_write", false}, {"connectors", true}, {"shell", false}};
}

void validate_permissions(const json& permissions) {
  if (!permissions.is_object()) throw Error("Ungültige Werkzeugrechte.");
  std::set<std::string> known(std::begin(kPermissionNames), std::end(kPermissionNames));
  for (auto& [name, value] : permissions.items())
    if (!known.count(name) || !value.is_boolean()) throw Error("Ungültige Werkzeugrechte.");
}

static bool flag(const json& permissions, const char* name) {
  auto it = permissions.find(name);
  return it != permissions.end() && it->is_boolean() && it->get<bool>();
}

bool tool_allowed(const json& p, const std::string& tool) {
  static const std::set<std::string> web{"get_weather", "search_web", "read_wikipedia", "open_web_search",
                                         "open_link",   "web_search", "read_webpage"};
  static const std::set<std::string> notes{"add_note",         "list_notes",        "add_task_list",    "add_task",
                                           "list_tasks",       "complete_task",     "flashcards_add",   "flashcards_review",
                                           "flashcards_grade", "flashcards_delete_deck", "set_reminder", "list_reminders",
                                           "cancel_reminder", "add_routine", "list_routines", "delete_routine"};
  // Quiz und Lern-Timer zeigen nur an, was das Modell schickt; sie lesen und speichern nichts.
  // Ebenso reines Rechnen ohne Daten des Nutzers. Hilfsagenten prüfen jedes ihrer Werkzeuge selbst.
  static const std::set<std::string> always{"clock",     "calc",        "quiz",        "study_timer", "unit_convert",
                                            "date_calc", "random_pick", "set_timer",   "delegate_tasks"};
  if (always.count(tool)) return true;
  if (tool == "currency_convert" || tool == "news_headlines") return flag(p, "web");
  static const std::set<std::string> pc{"system_info",  "open_app",      "clipboard_read", "clipboard_write", "find_files",
                                        "read_text_file", "open_file",   "lock_pc",        "list_folder",     "write_text_file",
                                        "create_folder",  "move_file",   "delete_file",    "list_windows",    "window_action",
                                        "set_volume",     "set_brightness", "power_action", "look_at_screen"};
  if (pc.count(tool)) return flag(p, "pc");
  // Beliebige Befehle: eigenes Recht, standardmäßig aus; jeder Aufruf braucht trotzdem eine Freigabe.
  if (tool == "run_powershell") return flag(p, "pc") && flag(p, "shell");
  if (web.count(tool)) return flag(p, "web");
  if (tool == "music_search" || tool == "media_control") return flag(p, "music");
  if (notes.count(tool)) return flag(p, "notes");
  if (tool == "earning_research" || tool == "plan_paid_work" || tool == "add_income" || tool == "list_income")
    return flag(p, "business");
  if (tool == "payout_options" || tool == "start_autopilot" || tool == "autopilot_status" || tool == "money_status" || tool == "money_engine") return flag(p, "business") && flag(p, "web");
  if (tool == "remember" || tool == "forget_memory" || tool == "save_skill" || tool == "use_skill" || tool == "list_skills" ||
      tool == "forget_skill" || tool == "search_conversations")
    return flag(p, "memory");
  static const std::set<std::string> google_read{"search_gmail", "list_calendar_events", "drive_search",
                                                 "drive_read",   "tasks_list",           "contacts_search"};
  if (google_read.count(tool)) return flag(p, "google_read");
  if (tool == "send_gmail" || tool == "create_calendar_event" || tool == "tasks_add") return flag(p, "google_write");
  // Eingebaute Werkzeuge beginnen nie mit diesem Präfix.
  if (tool.starts_with("mcp_")) return flag(p, "connectors");
  return false;
}

static bool is_required(const json& schema, const std::string& key) {
  auto it = schema.find("required");
  if (it == schema.end() || !it->is_array()) return false;
  for (auto& entry : *it)
    if (entry.is_string() && entry.get<std::string>() == key) return true;
  return false;
}

static void validate_object(const json& args, const json& schema) {
  if (!args.is_object()) throw Error("Werkzeugargumente müssen ein Objekt sein.");
  auto properties = schema.find("properties");
  if (properties == schema.end() || !properties->is_object()) throw Error("Ungültiges Werkzeugschema.");
  if (auto required = schema.find("required"); required != schema.end() && required->is_array()) {
    for (auto& key : *required)
      if (!key.is_string() || !args.contains(key.get<std::string>())) throw Error("Pflichtangabe fehlt.");
  }
  for (auto& [key, value] : args.items()) {
    auto rule = properties->find(key);
    if (rule == properties->end()) throw Error("Unbekanntes Werkzeugfeld: " + key);
    // Modelle senden für optionale Felder oft null; Werkzeuge lesen das als „fehlt“.
    if (value.is_null() && !is_required(schema, key)) continue;
    std::string type = rule->value("type", "");
    bool valid = false;
    if (type == "string") {
      valid = value.is_string() && value.get_ref<const std::string&>().size() <= 40000 &&
              value.get_ref<const std::string&>().find('\0') == std::string::npos;
    } else if (type == "integer") {
      valid = value.is_number_integer();
    } else if (type == "number") {
      valid = value.is_number() && std::isfinite(value.get<double>());
    } else if (type == "boolean") {
      valid = value.is_boolean();
    } else if (type == "array" && rule->contains("items") && (*rule)["items"].value("type", "") == "object") {
      if (!value.is_array()) throw Error("Liste für " + key + " erwartet.");
      auto limit = rule->find("maxItems");
      if (limit == rule->end() || !limit->is_number_integer() || limit->get<long long>() < 0 || value.size() > limit->get<size_t>())
        throw Error("Zu viele Einträge für " + key + ".");
      for (auto& item : value) validate_object(item, (*rule)["items"]);
      valid = true;
    } else if (type == "array" && rule->contains("items") && (*rule)["items"].value("type", "") == "string") {
      auto limit = rule->find("maxItems");
      if (!value.is_array() || limit == rule->end() || !limit->is_number_integer() || limit->get<long long>() < 0 ||
          value.size() > limit->get<size_t>())
        throw Error("Ungültige Liste für " + key + ".");
      for (auto& item : value)
        if (!item.is_string() || item.get_ref<const std::string&>().size() > 4000 ||
            item.get_ref<const std::string&>().find('\0') != std::string::npos)
          throw Error("Ungültiger Eintrag in " + key + ".");
      valid = true;
    }
    if (!valid) throw Error("Ungültiger Wert für " + key + ".");
    if (auto choices = rule->find("enum"); choices != rule->end() && choices->is_array()) {
      bool found = false;
      for (auto& choice : *choices) found = found || choice == value;
      if (!found) throw Error("Nicht erlaubter Wert für " + key + ".");
    }
  }
}

void validate_arguments(const json& args, const json& schema) {
  if (args.dump().size() > kMaxArgumentBytes) throw Error("Werkzeugargumente sind zu groß.");
  validate_object(args, schema);
}

void validate_message(const std::string& text) {
  if (trim(text).empty() || text.size() > kMaxMessageBytes || text.find('\0') != std::string::npos)
    throw Error("Nachricht ist leer, ungültig oder größer als 32 KB.");
}

}  // namespace james
