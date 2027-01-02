//! The drawing itself.
use windows::{
    core::{w, Interface, Result, HSTRING},
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_SIZE_F,
                },
                D2D1CreateFactory, ID2D1DeviceContext5, ID2D1Factory, ID2D1SvgElement,
                D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_SVG_ATTRIBUTE_STRING_TYPE_SVG, D2D1_SVG_VIEWBOX,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
                IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapInterpolationModeFant,
                WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
            },
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IStream, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            WinRT::{
                CreateRandomAccessStreamOverStream, CreateStreamOverRandomAccessStream,
                BSOS_DEFAULT,
            },
        },
        UI::Shell::SHCreateMemStream,
    },
};

/// Rows from the top, blue, green, red, alpha; the colours hold the alpha already.
#[derive(Debug)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
    /// Can be seen through.
    pub clear: bool,
}

pub fn any(bytes: &[u8], cx: u32) -> Result<Pixels> {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: undoes the start below on the same thread. Every COM object lives in the calls after it and is gone.
            unsafe { CoUninitialize() }
        }
    }
    // SAFETY: the first COM call of this thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _com = Com;
    // A PDF may have something before its mark.
    let head = &bytes[..bytes.len().min(1024)];
    if head.windows(5).any(|w| w == b"%PDF-") {
        pdf(bytes, cx)
    } else {
        svg(bytes, cx)
    }
}

/// `w` x `h` as large as fits into `cx` x `cx`.
fn fit(w: f32, h: f32, cx: u32) -> (u32, u32) {
    let k = cx as f32 / w.max(h);
    let side = |v: f32| ((v * k).round() as u32).clamp(1, cx);
    (side(w), side(h))
}

fn memory(bytes: &[u8]) -> Result<IStream> {
    // SAFETY: the bytes are copied during the call.
    unsafe { SHCreateMemStream(Some(bytes)) }.ok_or(E_FAIL.into())
}

fn wic() -> Result<IWICImagingFactory> {
    // SAFETY: COM runs on this thread (`any`).
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn pdf(bytes: &[u8], cx: u32) -> Result<Pixels> {
    let s = memory(bytes)?;
    // SAFETY: `s` is a live stream in memory, which the new one keeps.
    let s: IRandomAccessStream = unsafe { CreateRandomAccessStreamOverStream(&s, BSOS_DEFAULT) }?;
    // Fails for a file with a password.
    let doc = PdfDocument::LoadFromStreamAsync(&s)?.join()?;
    let page = doc.GetPage(0)?;
    let size = page.Size()?;
    if !(size.Width > 0.0 && size.Height > 0.0) {
        return Err(E_FAIL.into());
    }
    let (w, h) = fit(size.Width, size.Height, cx);
    let how = PdfPageRenderOptions::new()?;
    how.SetDestinationWidth(w)?;
    how.SetDestinationHeight(h)?;
    let out = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&out, &how)?.join()?;
    let wic = wic()?;
    // SAFETY: live COM objects of this thread; no pointer outlives its call.
    unsafe {
        let out: IStream = CreateStreamOverRandomAccessStream(&out)?;
        let dec =
            wic.CreateDecoderFromStream(&out, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame: IWICBitmapSource = dec.GetFrame(0)?.cast()?;
        let scaled = wic.CreateBitmapScaler()?;
        scaled.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        pixels(&scaled.cast()?, false)
    }
}

/// Direct2D leaves out texts, style sheets and pictures in a drawing, which makes it wrong: then there is no picture of it.
fn drawable(text: &str) -> bool {
    const LEFT_OUT: [&str; 8] = [
        "text",
        "style",
        "image",
        "foreignobject",
        "filter",
        "mask",
        "pattern",
        "marker",
    ];
    let t = text.to_ascii_lowercase();
    !LEFT_OUT.iter().any(|n| {
        t.match_indices(&format!("<{n}"))
            .any(|(i, m)| !t[i + m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()))
    })
}

fn svg(bytes: &[u8], cx: u32) -> Result<Pixels> {
    let text = std::str::from_utf8(bytes).map_err(|_| E_NOTIMPL)?;
    if !drawable(text) {
        return Err(E_NOTIMPL.into());
    }
    let wic = wic()?;
    let s = memory(bytes)?;
    // SAFETY: live COM objects made and used on this thread; every pointer handed over is a local that outlives its call.
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let on = |w, h| -> Result<_> {
            let b = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let how = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let t: ID2D1DeviceContext5 = d2d.CreateWicBitmapRenderTarget(&b, &how)?.cast()?;
            Ok((b, t))
        };
        let all = D2D_SIZE_F {
            width: cx as f32,
            height: cx as f32,
        };
        // The size is in the document, so it is read on a target that is thrown away.
        let doc = on(1, 1)?.1.CreateSvgDocument(&s, all)?;
        let (bw, bh) = size(&doc.GetRoot()?)?;
        let (w, h) = fit(bw, bh, cx);
        let (b, t) = on(w, h)?;
        s.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None)?;
        let full = D2D_SIZE_F {
            width: w as f32,
            height: h as f32,
        };
        let doc = t.CreateSvgDocument(&s, full)?;
        let root = doc.GetRoot()?;
        if !root.IsAttributeSpecified(w!("viewBox"), None).as_bool() {
            let all = format!("0 0 {bw} {bh}");
            root.SetAttributeValue3(
                w!("viewBox"),
                D2D1_SVG_ATTRIBUTE_STRING_TYPE_SVG,
                &HSTRING::from(all),
            )?;
        }
        for side in [w!("width"), w!("height")] {
            root.SetAttributeValue3(side, D2D1_SVG_ATTRIBUTE_STRING_TYPE_SVG, w!("100%"))?;
        }
        t.BeginDraw();
        t.Clear(Some(&D2D1_COLOR_F::default()));
        t.DrawSvgDocument(&doc);
        t.EndDraw(None, None)?;
        let p = pixels(&b.cast()?, true)?;
        // Nothing to see is no picture.
        p.data
            .iter()
            .any(|b| *b != 0)
            .then_some(p)
            .ok_or(E_FAIL.into())
    }
}

/// Width and height of the drawing: of its view box, or else as it says.
unsafe fn size(root: &ID2D1SvgElement) -> Result<(f32, f32)> {
    use windows::Win32::Graphics::Direct2D::{
        D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH, D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX, D2D1_SVG_LENGTH,
        D2D1_SVG_LENGTH_UNITS_NUMBER,
    };
    let fine =
        |w: f32, h: f32| (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h));
    let mut v = D2D1_SVG_VIEWBOX::default();
    // SAFETY: `root` is live; the out-pointers are locals of the very type and size that is named.
    unsafe {
        if root.IsAttributeSpecified(w!("viewBox"), None).as_bool()
            && root
                .GetAttributeValue2(
                    w!("viewBox"),
                    D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX,
                    (&raw mut v).cast(),
                    size_of_val(&v) as u32,
                )
                .is_ok()
            && let Some(s) = fine(v.width, v.height)
        {
            return Ok(s);
        }
        let side = |name| {
            let mut l = D2D1_SVG_LENGTH::default();
            root.GetAttributeValue2(
                name,
                D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH,
                (&raw mut l).cast(),
                size_of_val(&l) as u32,
            )
            .ok()
            .filter(|_| l.units == D2D1_SVG_LENGTH_UNITS_NUMBER)
            .map(|_| l.value)
        };
        side(w!("width"))
            .zip(side(w!("height")))
            .and_then(|(w, h)| fine(w, h))
            .ok_or(E_FAIL.into())
    }
}

/// # Safety
/// `s` is a live object of this thread.
unsafe fn pixels(s: &IWICBitmapSource, clear: bool) -> Result<Pixels> {
    // SAFETY: as above; the buffer is as long as the row length and the rows say.
    unsafe {
        let s = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, s)?;
        let (mut w, mut h) = (0, 0);
        s.GetSize(&mut w, &mut h)?;
        let mut data = vec![0u8; w as usize * h as usize * 4];
        s.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
        Ok(Pixels { w, h, data, clear })
    }
}

/// For Explorer, which deletes it.
pub fn bitmap(p: &Pixels) -> Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: p.w as i32,
            biHeight: -(p.h as i32), // rows from the top
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: `info` describes a bitmap of w x h x 4 bytes, which is the length of `data`, and `bits` is checked before use.
    unsafe {
        let h = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        if bits.is_null() {
            return Err(E_FAIL.into());
        }
        std::ptr::copy_nonoverlapping(p.data.as_ptr(), bits.cast(), p.data.len());
        Ok(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &Pixels, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.w + x) * 4) as usize;
        p.data[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn a_drawing_fills_its_picture() {
        // A view box, a size alone, and both.
        for head in [
            r#"viewBox="10 10 20 10""#,
            r#"width="200" height="100" viewBox="10 10 20 10""#,
        ] {
            let s = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" {head}><path fill="#f00" d="M10 10h10v10h-10z"/></svg>"##
            );
            let p = crate::picture(s.into_bytes(), 256).unwrap();
            assert_eq!((p.w, p.h, p.clear), (256, 128, true), "{head}");
            assert_eq!(at(&p, 20, 64), [0, 0, 255, 255], "red, {head}");
            assert_eq!(at(&p, 200, 64), [0; 4], "see-through, {head}");
        }
        let s = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><path fill="#0000ff" d="M0 0h20v20h-20z"/></svg>"##;
        let p = crate::picture(s.into(), 96).unwrap();
        assert_eq!(at(&p, 90, 90), [255, 0, 0, 255]);
    }

    #[test]
    fn what_cannot_be_drawn_right_gets_no_picture() {
        for bad in [
            "",
            "not a drawing",
            "%PDF-1.4 broken",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><text>a</text></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><style>.a{}</style></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0 0"><path d="M0 0h9v9z"/></svg>"#,
        ] {
            assert!(crate::picture(bad.into(), 64).is_err(), "{bad}");
        }
        assert!(drawable("<svg><maskless/><textured></svg>"));
    }

    #[test]
    fn the_first_page_of_a_pdf_is_shown() {
        // One page of 200 x 100 points, its left half red.
        let parts = [
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>",
            "<</Length 24>>stream\n1 0 0 rg 0 0 100 100 re f\nendstream",
        ];
        let (mut f, mut at_byte) = (String::from("%PDF-1.4\n"), vec![]);
        for (i, p) in parts.iter().enumerate() {
            at_byte.push(f.len());
            f += &format!("{} 0 obj{p}endobj\n", i + 1);
        }
        let x = f.len();
        f += "xref\n0 5\n0000000000 65535 f \n";
        for a in at_byte {
            f += &format!("{a:010} 00000 n \n");
        }
        f += &format!("trailer<</Size 5/Root 1 0 R>>startxref\n{x}\n%%EOF");
        let p = crate::picture(f.into_bytes(), 200).unwrap();
        assert_eq!((p.w, p.h, p.clear), (200, 100, false));
        assert_eq!(at(&p, 50, 50), [0, 0, 255, 255]);
        assert_eq!(at(&p, 150, 50), [255; 4]);
    }
}
