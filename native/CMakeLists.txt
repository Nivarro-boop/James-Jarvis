# James – nativer Windows-Kern in C++20.
# Ein kleines Programm: Fenster mit WebView2 (in Windows eingebaut), WinHTTP für Netzwerk,
# SQLite für lokale Daten. Die React-Oberfläche aus ../dist liegt neben der EXE.

cmake_minimum_required(VERSION 3.25)
project(James VERSION 0.1.0 LANGUAGES C CXX)

if(NOT MSVC)
  message(FATAL_ERROR "James wird mit MSVC (Visual Studio Build Tools) gebaut.")
endif()

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
# Statische C-Laufzeit: keine VC-Redistributable nötig, eine einzelne EXE.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

include(FetchContent)
set(FETCHCONTENT_QUIET ON)

# JSON (nur Header).
FetchContent_Declare(json
  URL https://github.com/nlohmann/json/releases/download/v3.11.3/json.tar.xz
  URL_HASH SHA256=d6c65aca6b1ed68e7a182f4757257b107ae403032760ed6ef121c9d55e81757d
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_MakeAvailable(json)

# SQLite als eine C-Datei.
FetchContent_Declare(sqlite
  URL https://www.sqlite.org/2024/sqlite-amalgamation-3460100.zip
  URL_HASH SHA256=77823cb110929c2bcb0f5d48e4833b5c59a8a6e40cdea3936b99e199dbbe5784
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_MakeAvailable(sqlite)
add_library(sqlite3 STATIC ${sqlite_SOURCE_DIR}/sqlite3.c)
target_include_directories(sqlite3 PUBLIC ${sqlite_SOURCE_DIR})
target_compile_definitions(sqlite3 PRIVATE SQLITE_OMIT_LOAD_EXTENSION SQLITE_DQS=0 SQLITE_THREADSAFE=1)

# WebView2-SDK (NuGet-Paket ist ein Zip).
FetchContent_Declare(webview2
  URL https://www.nuget.org/api/v2/package/Microsoft.Web.WebView2/1.0.2903.40
  URL_HASH SHA256=ef128016dd1e51c59178c827ed5b8aa3322c57afa8675d930f8109505542ad74
  DOWNLOAD_NAME webview2.zip
  DOWNLOAD_EXTRACT_TIMESTAMP ON)
FetchContent_MakeAvailable(webview2)
set(WEBVIEW2_DIR ${webview2_SOURCE_DIR}/build/native)

# Kern ohne Fenster: von App und Tests genutzt.
add_library(james_core STATIC
  src/util.cpp
  src/http.cpp
  src/settings.cpp
  src/secrets.cpp
  src/db.cpp
  src/security.cpp
  src/html.cpp
  src/calc.cpp
  src/learn.cpp
  src/tools.cpp
  src/gpu.cpp
  src/providers.cpp
  src/agent.cpp
  src/local_llm.cpp
  src/voice_server.cpp
  src/speech.cpp
  src/business.cpp
  src/autopilot.cpp
  src/learning.cpp
  src/money_engine.cpp
  src/gumroad.cpp
  src/oauth.cpp
  src/chatgpt.cpp
  src/google.cpp
  src/mcp.cpp
  src/ocr.cpp
  src/system_tools.cpp
  src/app.cpp)
target_include_directories(james_core PUBLIC src)
target_link_libraries(james_core PUBLIC nlohmann_json::nlohmann_json sqlite3 winhttp crypt32 shell32 ole32 bcrypt ws2_32 user32 windowsapp gdi32 dwmapi powrprof)
target_compile_definitions(james_core PUBLIC UNICODE _UNICODE WIN32_LEAN_AND_MEAN NOMINMAX _WIN32_WINNT=0x0A00)
target_compile_options(james_core PUBLIC /W4 /utf-8 /permissive- /EHsc /Zc:__cplusplus)
# Der Stimm-Server liegt als Python-Skript im Repo und wird in die EXE eingebettet.
file(READ ${CMAKE_CURRENT_SOURCE_DIR}/../voice-server/server.py VOICE_SCRIPT HEX)
string(REGEX REPLACE "([0-9a-f][0-9a-f])" "0x\\1," VOICE_SCRIPT "${VOICE_SCRIPT}")
file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/generated/voice_script.inc "${VOICE_SCRIPT}")
# Google-OAuth-Client der Desktop-App (nicht im Repo): liegt neben der Tauri-Version.
set(GOOGLE_CLIENT_FILE ${CMAKE_CURRENT_SOURCE_DIR}/../src-tauri/google-client.local.json)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${GOOGLE_CLIENT_FILE})
if(EXISTS ${GOOGLE_CLIENT_FILE})
  file(READ ${GOOGLE_CLIENT_FILE} GOOGLE_CLIENT HEX)
else()
  set(GOOGLE_CLIENT "")
endif()
string(REGEX REPLACE "([0-9a-f][0-9a-f])" "0x\\1," GOOGLE_CLIENT "${GOOGLE_CLIENT}")
file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/generated/google_client.inc
     "constexpr unsigned char kGoogleClientBytes[] = {${GOOGLE_CLIENT} 0};\nconst std::string kGoogleClient(reinterpret_cast<const char*>(kGoogleClientBytes), sizeof kGoogleClientBytes - 1);\n")
target_include_directories(james_core PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/generated)

add_executable(james WIN32 src/main.cpp src/james.rc)
target_include_directories(james PRIVATE ${WEBVIEW2_DIR}/include)
target_link_libraries(james PRIVATE james_core ${WEBVIEW2_DIR}/x64/WebView2LoaderStatic.lib dwmapi user32 gdi32 version shlwapi advapi32)
set_target_properties(james PROPERTIES OUTPUT_NAME "James")
target_link_options(james PRIVATE /OPT:REF /OPT:ICF /MANIFEST:NO)

enable_testing()
add_executable(james_tests tests/tests.cpp)
target_link_libraries(james_tests PRIVATE james_core)
add_test(NAME james_tests COMMAND james_tests)
