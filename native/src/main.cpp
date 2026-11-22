// James – Fenster, WebView2, Infobereich und Tastenkürzel.
// Die Oberfläche (React) liegt im Ordner "ui" neben der EXE und wird über https://james.local
// ausgeliefert. Befehle kommen per postMessage, Antworten und Ereignisse gehen denselben Weg zurück.

#include <windows.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <wrl.h>

#include <WebView2.h>
#include <WebView2EnvironmentOptions.h>

#include <atomic>
#include <memory>
#include <thread>

#include "app.hpp"
#include "html.hpp"
#include "settings.hpp"
#include "util.hpp"

using Microsoft::WRL::Callback;
using Microsoft::WRL::ComPtr;
using james::json;

namespace {

constexpr wchar_t kWindowClass[] = L"JamesWindow";
constexpr wchar_t kOrigin[] = L"https://james.local/";
constexpr UINT WM_APP_POST = WM_APP + 1;     // lParam: std::wstring* mit JSON
constexpr UINT WM_APP_HOTKEY = WM_APP + 2;   // lParam: std::pair<std::string, std::string>* (Kürzel, Fehler)
constexpr UINT WM_APP_TRAY = WM_APP + 3;
constexpr int kHotkeyId = 1;
constexpr int kMenuOpen = 1, kMenuQuit = 2;

HWND g_window = nullptr;
std::filesystem::path g_ui;
ComPtr<ICoreWebView2Environment> g_env;
ComPtr<ICoreWebView2Controller> g_controller;
ComPtr<ICoreWebView2> g_webview;
std::unique_ptr<james::App> g_app;
NOTIFYICONDATAW g_tray{};
bool g_quitting = false;

void post_json(const json& message) {
  if (!g_window) return;
  auto* text = new std::wstring(james::widen(message.dump(-1, ' ', false, json::error_handler_t::replace)));
  if (!PostMessageW(g_window, WM_APP_POST, 0, reinterpret_cast<LPARAM>(text))) delete text;
}

void show_window() {
  ShowWindow(g_window, IsIconic(g_window) ? SW_RESTORE : SW_SHOW);
  SetForegroundWindow(g_window);
  if (g_controller) g_controller->MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
}

std::filesystem::path exe_dir() {
  wchar_t path[MAX_PATH];
  GetModuleFileNameW(nullptr, path, MAX_PATH);
  return std::filesystem::path(path).parent_path();
}

/// Oberfläche neben der EXE ("ui"), beim Entwickeln der dist-Ordner im Repo.
std::filesystem::path find_ui() {
  std::error_code ec;
  auto dir = exe_dir();
  if (std::filesystem::exists(dir / L"ui" / L"index.html", ec)) return dir / L"ui";
  for (auto up = dir; up.has_parent_path() && up != up.parent_path(); up = up.parent_path())
    if (std::filesystem::exists(up / L"dist" / L"index.html", ec)) return up / L"dist";
  return dir / L"ui";
}

const wchar_t* mime_type(const std::filesystem::path& path) {
  auto ext = james::to_lower_ascii(james::narrow(path.extension().wstring()));
  if (ext == ".html") return L"text/html; charset=utf-8";
  if (ext == ".js" || ext == ".mjs") return L"text/javascript; charset=utf-8";
  if (ext == ".css") return L"text/css; charset=utf-8";
  if (ext == ".json") return L"application/json";
  if (ext == ".wasm") return L"application/wasm";
  if (ext == ".svg") return L"image/svg+xml";
  if (ext == ".png") return L"image/png";
  if (ext == ".jpg" || ext == ".jpeg") return L"image/jpeg";
  if (ext == ".ico") return L"image/x-icon";
  if (ext == ".woff2") return L"font/woff2";
  if (ext == ".woff") return L"font/woff";
  if (ext == ".onnx" || ext == ".bin" || ext == ".data") return L"application/octet-stream";
  if (ext == ".txt") return L"text/plain; charset=utf-8";
  return L"application/octet-stream";
}

/// Liefert eine Datei der Oberfläche mit Sicherheits-Headern (Isolation für mehrere Rechenkerne).
void serve(ICoreWebView2WebResourceRequestedEventArgs* args) {
  ComPtr<ICoreWebView2WebResourceRequest> request;
  args->get_Request(&request);
  LPWSTR raw = nullptr;
  request->get_Uri(&raw);
  std::wstring uri = raw ? raw : L"";
  CoTaskMemFree(raw);
  std::wstring rel = uri.substr(wcslen(kOrigin));
  rel = rel.substr(0, rel.find_first_of(L"?#"));
  if (rel.empty()) rel = L"index.html";
  std::wstring decoded = james::widen(james::percent_decode(james::narrow(rel)));
  auto target = std::filesystem::weakly_canonical(g_ui / decoded);
  auto root = std::filesystem::weakly_canonical(g_ui);
  bool inside = std::mismatch(root.begin(), root.end(), target.begin(), target.end()).first == root.end();
  std::error_code ec;
  int status = 200;
  std::string body;
  if (!inside || !std::filesystem::is_regular_file(target, ec)) {
    // Unbekannte Pfade: Einzelseiten-App, daher index.html.
    if (inside && target.extension().empty()) target = g_ui / L"index.html";
    else status = 404;
  }
  if (status == 200) {
    try {
      body = james::read_file(target);
    } catch (...) {
      status = 404;
    }
  }
  std::wstring headers =
      std::wstring(L"Content-Type: ") + (status == 200 ? mime_type(target) : L"text/plain") +
      L"\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\n"
      L"Cross-Origin-Resource-Policy: same-origin\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-cache\r\n"
      L"Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; "
      L"img-src 'self' data:; media-src 'self' blob:; connect-src 'self' https://huggingface.co https://*.huggingface.co "
      L"https://*.hf.co; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
  ComPtr<IStream> stream;
  stream.Attach(SHCreateMemStream(reinterpret_cast<const BYTE*>(body.data()), static_cast<UINT>(body.size())));
  ComPtr<ICoreWebView2WebResourceResponse> response;
  g_env->CreateWebResourceResponse(stream.Get(), status, status == 200 ? L"OK" : L"Not Found", headers.c_str(), &response);
  args->put_Response(response.Get());
}

void handle_window_command(const std::string& command) {
  if (command == "window_minimize") ShowWindow(g_window, SW_MINIMIZE);
  else if (command == "window_hide" || command == "window_close") ShowWindow(g_window, SW_HIDE);
  else if (command == "window_toggle_maximize") ShowWindow(g_window, IsZoomed(g_window) ? SW_RESTORE : SW_MAXIMIZE);
  else if (command == "window_drag") {
    ReleaseCapture();
    SendMessageW(g_window, WM_NCLBUTTONDOWN, HTCAPTION, 0);
  }
}

void on_message(const std::wstring& raw) {
  auto message = json::parse(james::narrow(raw), nullptr, false);
  if (!message.is_object() || !message.contains("id") || !message.contains("cmd") || !message["cmd"].is_string()) return;
  auto id = message["id"];
  auto command = message["cmd"].get<std::string>();
  auto args = message.value("args", json::object());
  if (james::starts_with(command, "window_")) {
    handle_window_command(command);
    post_json({{"id", id}, {"ok", true}, {"result", nullptr}});
    return;
  }
  // Jeder Befehl läuft im Hintergrund, damit das Fenster nie hängt.
  std::thread([id, command, args] {
    json reply = {{"id", id}};
    try {
      reply["ok"] = true;
      reply["result"] = g_app->invoke(command, args);
    } catch (const std::exception& error) {
      reply["ok"] = false;
      reply["error"] = error.what();
    }
    post_json(reply);
  }).detach();
}

/// "Alt+J", "Ctrl+Shift+F5" → Modifikatoren und Taste.
bool parse_hotkey(const std::string& text, UINT& modifiers, UINT& key) {
  modifiers = MOD_NOREPEAT;
  key = 0;
  size_t start = 0;
  while (start <= text.size()) {
    auto end = text.find('+', start);
    auto part = james::to_lower_ascii(james::trim(text.substr(start, end == std::string::npos ? std::string::npos : end - start)));
    if (part == "alt") modifiers |= MOD_ALT;
    else if (part == "ctrl" || part == "control" || part == "strg") modifiers |= MOD_CONTROL;
    else if (part == "shift") modifiers |= MOD_SHIFT;
    else if (part == "win" || part == "super" || part == "meta") modifiers |= MOD_WIN;
    else if (part.size() == 1 && isalnum(static_cast<unsigned char>(part[0]))) key = toupper(part[0]);
    else if (part == "space") key = VK_SPACE;
    else if (part.size() >= 2 && part[0] == 'f' && isdigit(static_cast<unsigned char>(part[1]))) {
      int n = std::atoi(part.c_str() + 1);
      if (n < 1 || n > 24) return false;
      key = VK_F1 + n - 1;
    } else return false;
    if (end == std::string::npos) break;
    start = end + 1;
  }
  return key != 0;
}

std::string register_hotkey(const std::string& hotkey) {
  UnregisterHotKey(g_window, kHotkeyId);
  if (james::trim(hotkey).empty()) return {};
  UINT modifiers, key;
  if (!parse_hotkey(hotkey, modifiers, key)) return "Das Tastenkürzel " + hotkey + " ist ungültig.";
  if (!RegisterHotKey(g_window, kHotkeyId, modifiers, key))
    return "Das Tastenkürzel " + hotkey + " ist schon von einem anderen Programm belegt.";
  return {};
}

void set_autostart(bool enabled) {
  HKEY key;
  if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Run", 0, nullptr, 0, KEY_SET_VALUE,
                      nullptr, &key, nullptr) != ERROR_SUCCESS)
    throw james::Error("Der Autostart konnte nicht geändert werden.");
  LSTATUS result;
  if (enabled) {
    wchar_t path[MAX_PATH];
    GetModuleFileNameW(nullptr, path, MAX_PATH);
    std::wstring value = L"\"" + std::wstring(path) + L"\" --autostart";
    result = RegSetValueExW(key, L"James", 0, REG_SZ, reinterpret_cast<const BYTE*>(value.c_str()),
                            static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t)));
  } else {
    result = RegDeleteValueW(key, L"James");
    if (result == ERROR_FILE_NOT_FOUND) result = ERROR_SUCCESS;
  }
  RegCloseKey(key);
  if (result != ERROR_SUCCESS) throw james::Error("Der Autostart konnte nicht geändert werden.");
}

void add_tray(HINSTANCE instance) {
  g_tray.cbSize = sizeof g_tray;
  g_tray.hWnd = g_window;
  g_tray.uID = 1;
  g_tray.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
  g_tray.uCallbackMessage = WM_APP_TRAY;
  g_tray.hIcon = static_cast<HICON>(LoadImageW(instance, MAKEINTRESOURCEW(1), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
                                               GetSystemMetrics(SM_CYSMICON), 0));
  wcscpy_s(g_tray.szTip, L"James");
  Shell_NotifyIconW(NIM_ADD, &g_tray);
}

void tray_menu() {
  HMENU menu = CreatePopupMenu();
  AppendMenuW(menu, MF_STRING, kMenuOpen, L"James öffnen");
  AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
  AppendMenuW(menu, MF_STRING, kMenuQuit, L"Beenden");
  POINT point;
  GetCursorPos(&point);
  SetForegroundWindow(g_window);
  int choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, g_window, nullptr);
  DestroyMenu(menu);
  if (choice == kMenuOpen) show_window();
  if (choice == kMenuQuit) {
    g_quitting = true;
    DestroyWindow(g_window);
  }
}

void create_webview() {
  auto options = Microsoft::WRL::Make<CoreWebView2EnvironmentOptions>();
  // Antworten sollen vorgelesen werden dürfen, ohne dass vorher geklickt wurde.
  std::wstring arguments = L"--autoplay-policy=no-user-gesture-required";
  // Nur zum Entwickeln: Fernsteuerung der Oberfläche für automatische Prüfungen.
  if (auto port = james::env_path(L"JAMES_DEBUG_PORT")) arguments += L" --remote-debugging-port=" + port->wstring();
  options->put_AdditionalBrowserArguments(arguments.c_str());
  auto data = james::env_path(L"LOCALAPPDATA").value_or(exe_dir()) / L"James" / L"WebView2";
  HRESULT hr = CreateCoreWebView2EnvironmentWithOptions(
      nullptr, data.c_str(), options.Get(),
      Callback<ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler>([](HRESULT result, ICoreWebView2Environment* env) {
        if (FAILED(result)) {
          MessageBoxW(g_window, L"WebView2 konnte nicht starten. Bitte die WebView2-Runtime von Microsoft installieren.", L"James",
                      MB_ICONERROR);
          return result;
        }
        g_env = env;
        return env->CreateCoreWebView2Controller(
            g_window, Callback<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>([](HRESULT result,
                                                                                              ICoreWebView2Controller* controller) {
                        if (FAILED(result)) return result;
                        g_controller = controller;
                        g_controller->get_CoreWebView2(&g_webview);
                        COREWEBVIEW2_COLOR background{255, 11, 13, 16};
                        ComPtr<ICoreWebView2Controller2> controller2;
                        if (SUCCEEDED(g_controller.As(&controller2))) controller2->put_DefaultBackgroundColor(background);
                        RECT bounds;
                        GetClientRect(g_window, &bounds);
                        g_controller->put_Bounds(bounds);

                        ComPtr<ICoreWebView2Settings> settings;
                        g_webview->get_Settings(&settings);
                        settings->put_IsStatusBarEnabled(FALSE);
                        settings->put_AreDevToolsEnabled(james::env_path(L"JAMES_DEVTOOLS").has_value());
                        settings->put_IsZoomControlEnabled(FALSE);
                        ComPtr<ICoreWebView2Settings3> settings3;
                        if (SUCCEEDED(settings.As(&settings3))) settings3->put_AreBrowserAcceleratorKeysEnabled(FALSE);
                        ComPtr<ICoreWebView2Settings9> settings9;
                        if (SUCCEEDED(settings.As(&settings9))) settings9->put_IsNonClientRegionSupportEnabled(TRUE);

                        g_webview->AddScriptToExecuteOnDocumentCreated(L"window.__JAMES_NATIVE__ = true;", nullptr);
                        g_webview->AddWebResourceRequestedFilter(L"https://james.local/*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
                        g_webview->add_WebResourceRequested(
                            Callback<ICoreWebView2WebResourceRequestedEventHandler>(
                                [](ICoreWebView2*, ICoreWebView2WebResourceRequestedEventArgs* args) {
                                  serve(args);
                                  return S_OK;
                                })
                                .Get(),
                            nullptr);
                        g_webview->add_WebMessageReceived(
                            Callback<ICoreWebView2WebMessageReceivedEventHandler>(
                                [](ICoreWebView2*, ICoreWebView2WebMessageReceivedEventArgs* args) {
                                  LPWSTR source = nullptr;
                                  args->get_Source(&source);
                                  bool trusted = source && james::starts_with(james::narrow(source), "https://james.local/");
                                  CoTaskMemFree(source);
                                  LPWSTR text = nullptr;
                                  if (trusted && SUCCEEDED(args->get_WebMessageAsJson(&text)) && text) on_message(text);
                                  CoTaskMemFree(text);
                                  return S_OK;
                                })
                                .Get(),
                            nullptr);
                        // Mikrofon nur für die eigene Oberfläche.
                        g_webview->add_PermissionRequested(
                            Callback<ICoreWebView2PermissionRequestedEventHandler>(
                                [](ICoreWebView2*, ICoreWebView2PermissionRequestedEventArgs* args) {
                                  COREWEBVIEW2_PERMISSION_KIND kind;
                                  args->get_PermissionKind(&kind);
                                  LPWSTR uri = nullptr;
                                  args->get_Uri(&uri);
                                  bool own = uri && james::starts_with(james::narrow(uri), "https://james.local/");
                                  CoTaskMemFree(uri);
                                  if (own && (kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE ||
                                              kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ))
                                    args->put_State(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                                  else
                                    args->put_State(COREWEBVIEW2_PERMISSION_STATE_DENY);
                                  return S_OK;
                                })
                                .Get(),
                            nullptr);
                        // Fremde Seiten öffnen sich im Browser des Nutzers, nie im App-Fenster.
                        auto open_external = [](const std::string& url) {
                          if (james::safe_browser_url(url))
                            ShellExecuteW(nullptr, L"open", james::widen(url).c_str(), nullptr, nullptr, SW_SHOWNORMAL);
                        };
                        g_webview->add_NewWindowRequested(
                            Callback<ICoreWebView2NewWindowRequestedEventHandler>(
                                [open_external](ICoreWebView2*, ICoreWebView2NewWindowRequestedEventArgs* args) {
                                  LPWSTR uri = nullptr;
                                  args->get_Uri(&uri);
                                  if (uri) open_external(james::narrow(uri));
                                  CoTaskMemFree(uri);
                                  args->put_Handled(TRUE);
                                  return S_OK;
                                })
                                .Get(),
                            nullptr);
                        g_webview->add_NavigationStarting(
                            Callback<ICoreWebView2NavigationStartingEventHandler>(
                                [open_external](ICoreWebView2*, ICoreWebView2NavigationStartingEventArgs* args) {
                                  LPWSTR uri = nullptr;
                                  args->get_Uri(&uri);
                                  std::string target = uri ? james::narrow(uri) : "";
                                  CoTaskMemFree(uri);
                                  auto dev = james::env_path(L"JAMES_DEV_URL");
                                  bool allowed = james::starts_with(target, "https://james.local/") ||
                                                 (dev && james::starts_with(target, james::narrow(dev->wstring())));
                                  if (!allowed) {
                                    args->put_Cancel(TRUE);
                                    open_external(target);
                                  }
                                  return S_OK;
                                })
                                .Get(),
                            nullptr);
                        auto dev = james::env_path(L"JAMES_DEV_URL");
                        g_webview->Navigate(dev ? dev->c_str() : L"https://james.local/index.html");
                        return S_OK;
                      })
                      .Get());
      }).Get());
  if (FAILED(hr))
    MessageBoxW(g_window, L"WebView2 fehlt. Bitte die WebView2-Runtime von Microsoft installieren.", L"James", MB_ICONERROR);
}

LRESULT CALLBACK window_proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
  switch (message) {
    case WM_NCCALCSIZE:
      // Ohne Titelleiste: die Oberfläche zeichnet ihre eigene. Ränder zum Ziehen bleiben.
      if (wparam) {
        auto* params = reinterpret_cast<NCCALCSIZE_PARAMS*>(lparam);
        LONG top = params->rgrc[0].top;
        DefWindowProcW(hwnd, message, wparam, lparam);
        if (!IsZoomed(hwnd)) params->rgrc[0].top = top;
        return 0;
      }
      break;
    case WM_SIZE:
      if (g_controller) {
        RECT bounds;
        GetClientRect(hwnd, &bounds);
        g_controller->put_Bounds(bounds);
      }
      return 0;
    case WM_MOVE:
      if (g_controller) g_controller->NotifyParentWindowPositionChanged();
      return 0;
    case WM_GETMINMAXINFO: {
      UINT dpi = GetDpiForWindow(hwnd);
      auto* info = reinterpret_cast<MINMAXINFO*>(lparam);
      info->ptMinTrackSize = {MulDiv(760, dpi, 96), MulDiv(520, dpi, 96)};
      return 0;
    }
    case WM_DPICHANGED: {
      auto* rect = reinterpret_cast<RECT*>(lparam);
      SetWindowPos(hwnd, nullptr, rect->left, rect->top, rect->right - rect->left, rect->bottom - rect->top,
                   SWP_NOZORDER | SWP_NOACTIVATE);
      return 0;
    }
    case WM_APP_POST: {
      std::unique_ptr<std::wstring> text(reinterpret_cast<std::wstring*>(lparam));
      if (g_webview) g_webview->PostWebMessageAsJson(text->c_str());
      return 0;
    }
    case WM_APP_HOTKEY: {
      auto* request = reinterpret_cast<std::pair<std::string, std::string>*>(lparam);
      request->second = register_hotkey(request->first);
      return 0;
    }
    case WM_HOTKEY:
      if (wparam == kHotkeyId) show_window();
      return 0;
    case WM_APP_TRAY:
      if (LOWORD(lparam) == WM_LBUTTONUP || LOWORD(lparam) == WM_LBUTTONDBLCLK || LOWORD(lparam) == NIN_BALLOONUSERCLICK) show_window();
      else if (LOWORD(lparam) == WM_RBUTTONUP) tray_menu();
      return 0;
    case WM_CLOSE:
      // Schließen legt James in den Infobereich; Beenden geht über das Menü dort.
      if (!g_quitting) {
        ShowWindow(hwnd, SW_HIDE);
        return 0;
      }
      break;
    case WM_DESTROY:
      Shell_NotifyIconW(NIM_DELETE, &g_tray);
      PostQuitMessage(0);
      return 0;
  }
  return DefWindowProcW(hwnd, message, wparam, lparam);
}

}  // namespace

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, LPWSTR command_line, int show) {
  // Nur eine Instanz: ein zweiter Start holt das vorhandene Fenster nach vorn.
  HANDLE single = CreateMutexW(nullptr, TRUE, L"Local\\JamesAssistantSingleInstance");
  if (GetLastError() == ERROR_ALREADY_EXISTS) {
    if (HWND existing = FindWindowW(kWindowClass, nullptr)) {
      ShowWindow(existing, IsIconic(existing) ? SW_RESTORE : SW_SHOW);
      SetForegroundWindow(existing);
    }
    return 0;
  }
  CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
  g_ui = find_ui();

  WNDCLASSEXW wc{sizeof wc};
  wc.lpfnWndProc = window_proc;
  wc.hInstance = instance;
  wc.hIcon = LoadIconW(instance, MAKEINTRESOURCEW(1));
  wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
  wc.hbrBackground = CreateSolidBrush(RGB(11, 13, 16));
  wc.lpszClassName = kWindowClass;
  RegisterClassExW(&wc);

  UINT dpi = GetDpiForSystem();
  int width = MulDiv(1320, dpi, 96), height = MulDiv(820, dpi, 96);
  RECT work;
  SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
  width = std::min<int>(width, work.right - work.left);
  height = std::min<int>(height, work.bottom - work.top);
  g_window = CreateWindowExW(0, kWindowClass, L"James", WS_OVERLAPPEDWINDOW, work.left + (work.right - work.left - width) / 2,
                             work.top + (work.bottom - work.top - height) / 2, width, height, nullptr, nullptr, instance, nullptr);
  BOOL dark = TRUE;
  DwmSetWindowAttribute(g_window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark, sizeof dark);
  SetWindowPos(g_window, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);

  try {
    james::Desktop desktop;
    desktop.set_hotkey = [](const std::string& hotkey) {
      std::pair<std::string, std::string> request{hotkey, {}};
      SendMessageW(g_window, WM_APP_HOTKEY, 0, reinterpret_cast<LPARAM>(&request));
      if (!request.second.empty()) throw james::Error(request.second);
    };
    desktop.set_autostart = set_autostart;
    // Sprechblase am Symbol im Infobereich; Windows zeigt sie als Benachrichtigung, auch bei verborgenem Fenster.
    desktop.notify = [](const std::string& title, const std::string& text) {
      NOTIFYICONDATAW note = g_tray;
      note.uFlags = NIF_INFO;
      note.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
      wcsncpy_s(note.szInfoTitle, james::widen(title).c_str(), _TRUNCATE);
      wcsncpy_s(note.szInfo, james::widen(text).c_str(), _TRUNCATE);
      Shell_NotifyIconW(NIM_MODIFY, &note);
    };
    g_app = std::make_unique<james::App>(james::config_dir(), [](const json& event) { post_json({{"event", "jarvis"}, {"payload", event}}); },
                                         desktop);
  } catch (const std::exception& error) {
    MessageBoxW(g_window, james::widen(std::string("James konnte nicht starten: ") + error.what()).c_str(), L"James", MB_ICONERROR);
    return 1;
  }
  register_hotkey(g_app->settings()["hotkey"].get<std::string>());
  add_tray(instance);
  bool hidden = std::wstring(command_line).find(L"--autostart") != std::wstring::npos;
  ShowWindow(g_window, hidden ? SW_HIDE : show);
  create_webview();

  MSG msg;
  while (GetMessageW(&msg, nullptr, 0, 0)) {
    TranslateMessage(&msg);
    DispatchMessageW(&msg);
  }
  // Laufende Hintergrundarbeit endet mit dem Prozess; der Stimm-Server über sein Job-Objekt.
  if (single) CloseHandle(single);
  ExitProcess(0);
}
