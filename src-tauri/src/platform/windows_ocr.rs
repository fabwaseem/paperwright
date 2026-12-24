// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use super::{Ocr, SeenWord};
use crate::error::{AppError, Res};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;

pub struct WindowsOcr;

fn fail(e: windows::core::Error) -> AppError {
    tracing::error!(%e, "windows ocr");
    AppError::new(
        "ocr",
        "Windows text recognition did not start.",
        "Check that a language with text recognition is installed under Windows Settings, Time & language.",
    )
}

impl Ocr for WindowsOcr {
    fn languages(&self) -> Res<Vec<(String, String)>> {
        let l = OcrEngine::AvailableRecognizerLanguages().map_err(fail)?;
        l.into_iter()
            .map(|l| Ok((l.LanguageTag()?.to_string(), l.DisplayName()?.to_string())))
            .collect::<windows::core::Result<_>>()
            .map_err(fail)
    }

    fn max_side(&self) -> u32 {
        OcrEngine::MaxImageDimension().unwrap_or(2600)
    }

    fn read(&self, bgrx: &[u8], w: u32, h: u32, language: Option<&str>) -> Res<Vec<SeenWord>> {
        let engine = match language {
            Some(t) => OcrEngine::TryCreateFromLanguage(
                &Language::CreateLanguage(&HSTRING::from(t)).map_err(fail)?,
            ),
            None => OcrEngine::TryCreateFromUserProfileLanguages(),
        }
        .map_err(fail)?;
        let run = || -> windows::core::Result<Vec<SeenWord>> {
            let dw = DataWriter::new()?;
            dw.WriteBytes(bgrx)?;
            let bmp = SoftwareBitmap::CreateCopyFromBuffer(
                &dw.DetachBuffer()?,
                BitmapPixelFormat::Bgra8,
                w as i32,
                h as i32,
            )?;
            let r = engine.RecognizeAsync(&bmp)?.join()?;
            let mut out = Vec::new();
            for line in r.Lines()? {
                for word in line.Words()? {
                    let b = word.BoundingRect()?;
                    out.push(SeenWord {
                        text: word.Text()?.to_string(),
                        x: b.X.into(),
                        y: b.Y.into(),
                        w: b.Width.into(),
                        h: b.Height.into(),
                    });
                }
            }
            Ok(out)
        };
        run().map_err(fail)
    }
}
