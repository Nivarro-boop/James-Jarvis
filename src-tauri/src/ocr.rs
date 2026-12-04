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
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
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

#[cfg(all(test, windows))]
mod tests {
    use std::io::Write;

    /// Baut ein einfarbiges PNG (8 Bit RGBA) ohne zusätzliche Bibliothek.
    fn rgba_png(width: u32, height: u32) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&crc.sum().to_be_bytes());
        }
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut raw = Vec::new();
        for _ in 0..height {
            raw.push(0);
            for _ in 0..width {
                raw.extend_from_slice(&[255, 255, 255, 255]);
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&raw).unwrap();
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &z.finish().unwrap());
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn rgba_png_reaches_the_ocr_engine() {
        // Früher: „The bitmap pixel format is unsupported“ bei jedem RGBA-PNG.
        match super::recognize(&rgba_png(64, 64)) {
            Ok(text) => assert!(text.trim().is_empty()),
            Err(e) if e.to_string().contains("fehlt die Texterkennung") => {
                eprintln!("Übersprungen: keine OCR-Sprache installiert.");
            }
            Err(e) => panic!("{e}"),
        }
    }
}
