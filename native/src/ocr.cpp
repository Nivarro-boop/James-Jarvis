#include "ocr.hpp"

#include <exception>
#include <thread>

#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>

#include "util.hpp"

namespace james {

void check_ocr_image(const std::string& bytes) {
  if (bytes.size() > 8 * 1024 * 1024) throw Error("Bitte ein Bild bis 8 MiB auswählen.");
  bool png = bytes.starts_with("\x89PNG\r\n\x1a\n");
  bool jpeg = bytes.size() >= 3 && static_cast<unsigned char>(bytes[0]) == 0xff && static_cast<unsigned char>(bytes[1]) == 0xd8 &&
              static_cast<unsigned char>(bytes[2]) == 0xff;
  if (!png && !jpeg) throw Error("Bitte ein PNG- oder JPEG-Bild auswählen.");
}

namespace {

std::string recognize_in_mta(const std::string& bytes) {
  using namespace winrt;
  using namespace winrt::Windows::Graphics::Imaging;
  using namespace winrt::Windows::Media::Ocr;
  using namespace winrt::Windows::Storage::Streams;
  try {
    init_apartment(apartment_type::multi_threaded);
    InMemoryRandomAccessStream stream;
    DataWriter writer(stream.GetOutputStreamAt(0));
    writer.WriteBytes(array_view<const uint8_t>(reinterpret_cast<const uint8_t*>(bytes.data()),
                                                reinterpret_cast<const uint8_t*>(bytes.data()) + bytes.size()));
    writer.StoreAsync().get();
    writer.DetachStream();
    stream.Seek(0);
    auto decoder = BitmapDecoder::CreateAsync(stream).get();
    auto limit = OcrEngine::MaxImageDimension();
    if (decoder.PixelWidth() > limit || decoder.PixelHeight() > limit)
      throw Error("Bild zu groß für Windows-OCR. Bitte den relevanten Bereich zuschneiden.");
    auto engine = OcrEngine::TryCreateFromUserProfileLanguages();
    if (!engine) throw Error("Für die Windows-Anzeigesprache fehlt die Texterkennung.");
    auto bitmap = decoder.GetSoftwareBitmapAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied).get();
    auto result = engine.RecognizeAsync(bitmap).get();
    std::string text;
    for (auto&& line : result.Lines()) {
      if (!text.empty()) text += '\n';
      text += to_string(line.Text());
    }
    return text;
  } catch (const hresult_error& error) {
    throw Error("Texterkennung fehlgeschlagen: " + to_string(error.message()));
  }
}

}  // namespace

std::string recognize_text(const std::string& bytes) {
  check_ocr_image(bytes);
  // WinRT darf nur in einem Mehrfach-Apartment blockierend warten; der aufrufende Thread kann ein
  // Einzel-Apartment sein (Fenster, COM). Darum läuft die Erkennung in einem eigenen Thread.
  std::string text;
  std::exception_ptr failure;
  std::thread worker([&] {
    try {
      text = recognize_in_mta(bytes);
    } catch (...) {
      failure = std::current_exception();
    }
    winrt::uninit_apartment();
  });
  worker.join();
  if (failure) std::rethrow_exception(failure);
  return text;
}

}  // namespace james
