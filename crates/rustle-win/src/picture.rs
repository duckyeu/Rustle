//! Reads pictures in every format that this Windows knows: WebP, BMP, GIF, TIFF, and more
//! with the extensions from its store.

use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
    WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::Result;

/// Width, height and straight RGBA pixels of a picture file. `None` if Windows cannot read
/// it, or if a side is longer than `longest`. Takes a moment, so not for the thread that draws.
pub fn read_picture(file: &[u8], longest: u32) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: balanced below, on the same thread, after everything from `decode` is gone.
    let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let picture = decode(file, longest).ok().flatten();
    if entered {
        // SAFETY: only after a successful CoInitializeEx.
        unsafe { CoUninitialize() };
    }
    picture
}

fn decode(file: &[u8], longest: u32) -> Result<Option<(u32, u32, Vec<u8>)>> {
    // SAFETY: plain COM calls on a thread that has entered COM. The stream has a copy of the
    // file, and the buffer is exactly as large as its description says.
    unsafe {
        let Some(stream) = SHCreateMemStream(Some(file)) else {
            return Ok(None);
        };
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        // The first one, if it moves.
        let frame = decoder.GetFrame(0)?;
        let (mut wide, mut tall) = (0, 0);
        frame.GetSize(&mut wide, &mut tall)?;
        if wide == 0 || tall == 0 || wide.max(tall) > longest {
            return Ok(None);
        }
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &frame)?;
        let mut pixels = vec![0; wide as usize * tall as usize * 4];
        source.CopyPixels(std::ptr::null(), wide * 4, &mut pixels)?;
        Ok(Some((wide, tall, pixels)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bitmap file with three points beside each other.
    fn bitmap() -> Vec<u8> {
        let mut file = b"BM".to_vec();
        let numbers = [54 + 12, 0, 54, 40, 3, 1, 1 | 24 << 16, 0, 12, 0, 0, 0, 0];
        file.extend(numbers.iter().flat_map(|number: &i32| number.to_le_bytes()));
        file.extend([30, 20, 10, 0, 0, 255, 255, 0, 0, 0, 0, 0]);
        file
    }

    #[test]
    fn reads_what_windows_knows() {
        let (wide, tall, pixels) = read_picture(&bitmap(), 100).unwrap();
        assert_eq!((wide, tall), (3, 1));
        assert_eq!(pixels, [10, 20, 30, 255, 255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn refuses_nonsense_and_giants() {
        assert_eq!(read_picture(b"not a picture", 100), None);
        assert_eq!(read_picture(&[], 100), None);
        assert_eq!(read_picture(&bitmap()[..40], 100), None);
        assert_eq!(read_picture(&bitmap(), 2), None);
    }
}
