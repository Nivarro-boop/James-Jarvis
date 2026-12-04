use base64::{engine::general_purpose::STANDARD, Engine};

#[tauri::command]
pub async fn screenshot_text(image: String) -> Result<String, String> {
    if image.len() > 4 * (8 * 1024 * 1024usize).div_ceil(3) {
        return Err("Bitte ein Bild bis 8 MiB auswählen.".into());
    }
    let bytes = STANDARD.decode(image).map_err(|_| "Ungültige Bilddaten.")?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") && !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err("Bitte ein PNG- oder JPEG-Bild auswählen.".into());
    }
    tokio::task::spawn_blocking(move || recognize(&bytes))
        .await
        .map_err(|_| "Texterkennung unterbrochen.".to_owned())?
        .map_err(|error| error.to_string())
}

#[cfg(windows)]
pub fn recognize_stream(
    stream: &windows::Storage::Streams::IRandomAccessStream,
) -> anyhow::Result<String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
    use windows::Media::Ocr::OcrEngine;
    let decoder = BitmapDecoder::CreateAsync(stream)?.get()?;
    let limit = OcrEngine::MaxImageDimension()?;
    if decoder.PixelWidth()? > limit || decoder.PixelHeight()? > limit {
        anyhow::bail!("Bild zu groß für Windows-OCR. Bitte den relevanten Bereich zuschneiden.");
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| anyhow::anyhow!("Für die Windows-Anzeigesprache fehlt die Texterkennung."))?;
    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Gray8, BitmapAlphaMode::Ignore)?
        .get()?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let lines = result.Lines()?;
    let mut text = Vec::new();
    for index in 0..lines.Size()? {
        text.push(lines.GetAt(index)?.Text()?.to_string());
    }
    Ok(text.join("\n"))
}

#[cfg(windows)]
pub fn recognize(bytes: &[u8]) -> anyhow::Result<String> {
    use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let ras: IRandomAccessStream = windows::core::Interface::cast(&stream)?;
    recognize_stream(&ras)
}

#[cfg(not(windows))]
pub fn recognize(_: &[u8]) -> anyhow::Result<String> {
    anyhow::bail!("Die lokale Texterkennung benötigt Windows.")
}
