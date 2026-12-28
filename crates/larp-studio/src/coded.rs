//! Pictures as files in the forms Windows itself writes (its imaging component): JPEG, and JPEG XR for a picture of a screen in HDR.
use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, HGLOBAL};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, PROPBAG2};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, PCWSTR, PWSTR, w};

/// How good a file is that leaves something out: hardly to be told from the picture itself.
const QUALITY: f32 = 0.95;

/// `texels`: blue, green, red, a byte each, with nothing between the rows.
pub(super) fn jpeg(size: [u32; 2], texels: &[u8]) -> Result<Vec<u8>, String> {
    // (Without the second one, small red lights on black run out into squares.)
    let wishes = [(w!("ImageQuality"), VARIANT::from(QUALITY)), (w!("JpegYCrCbSubsampling"), VARIANT::from(WICJpegYCrCbSubsampling444.0 as u8))];
    alone(|| write(&GUID_ContainerFormatJpeg, &GUID_WICPixelFormat24bppBGR, 3, size, texels, &wishes))
}

/// `texels`: red, green, blue, and one, a half float each: light, where one is 80 nits, in BT.709's colours or beyond them.
pub(super) fn jpeg_xr(size: [u32; 2], texels: &[u8]) -> Result<Vec<u8>, String> {
    let wishes = [(w!("ImageQuality"), VARIANT::from(QUALITY))];
    alone(|| write(&GUID_ContainerFormatWmp, &GUID_WICPixelFormat64bppRGBAHalf, 8, size, texels, &wishes))
}

/// On a thread of its own: what the game's has of COM stays as it is.
fn alone(f: impl FnOnce() -> windows::core::Result<Vec<u8>>) -> Result<Vec<u8>, String> {
    struct Ours<F>(F);
    // SAFETY: what it has are plain values, and who made it waits for its end.
    unsafe impl<F> Send for Ours<F> {}
    let f = Ours(f);
    std::thread::scope(|s| {
        let done = s.spawn(move || {
            let f = f;
            // SAFETY: this thread's, and undone at its end, when nothing of it is left.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
            let file = (f.0)();
            // SAFETY: as above.
            unsafe { CoUninitialize() };
            file
        });
        done.join().map_err(|_| "its writer is gone".to_string())?.map_err(|e| e.to_string())
    })
}

fn write(form: &GUID, format: &GUID, bytes: u32, [width, height]: [u32; 2], texels: &[u8], wishes: &[(PCWSTR, VARIANT)]) -> windows::core::Result<Vec<u8>> {
    // SAFETY: COM is there for this thread (`alone`), and all that is handed over lives longer than each call.
    unsafe {
        let windows: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let encoder = windows.CreateEncoder(form, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame: IWICBitmapFrameEncode = frame.ok_or(E_POINTER)?;
        if let Some(options) = &options {
            for (name, value) in wishes {
                options.Write(1, &PROPBAG2 { pstrName: PWSTR(name.as_ptr().cast_mut()), ..Default::default() }, value)?;
            }
        }
        frame.Initialize(options.as_ref())?;
        frame.SetSize(width, height)?;
        let mut taken = *format;
        frame.SetPixelFormat(&mut taken)?;
        if taken != *format {
            return Err(E_NOTIMPL.into());
        }
        frame.WritePixels(height, width * bytes, texels)?;
        frame.Commit()?;
        encoder.Commit()?;

        let mut about = STATSTG::default();
        stream.Stat(&mut about, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut file = vec![0; about.cbSize as usize];
        let mut read = 0;
        stream.Read(file.as_mut_ptr().cast(), file.len() as u32, Some(&mut read)).ok()?;
        file.truncate(read as usize);
        Ok(file)
    }
}

/// The texels of a file, in `format`: how it is seen by who opens it.
#[cfg(test)]
pub(super) fn opened(file: &[u8], format: &GUID, bytes: u32) -> ([u32; 2], GUID, Vec<u8>) {
    let mut seen = ([0; 2], GUID::zeroed());
    let texels = alone(|| {
        // SAFETY: as in `write`.
        unsafe {
            let windows: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = windows.CreateStream()?;
            stream.InitializeFromMemory(file)?;
            let decoder = windows.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;
            seen = ([width, height], decoder.GetContainerFormat()?);
            let texels = WICConvertBitmapSource(format, &frame)?;
            let mut out = vec![0; (width * height * bytes) as usize];
            texels.CopyPixels(std::ptr::null(), width * bytes, &mut out)?;
            Ok(out)
        }
    });
    (seen.0, seen.1, texels.unwrap())
}
