//! The icon compiled into an exe file, read as a picture without running any of its code.
//!
//! The file may be damaged or half written, so nothing in it is believed: every size is checked before Windows
//! gets to see the data, and what does not fit is passed over.

use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode};
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The largest picture that is read or made. Icons end at 256 px; some hold a PNG of 512 or 1024.
const MAX: u32 = 1024;

/// The icon of an exe (or dll) as `px`×`px` RGBA pixels with straight alpha, row by row. `None`: the file has no
/// icon, is no exe or cannot be read. Icon group 1 – the one Explorer shows for our programs –, else the first
/// group. Reads the file, so not for the thread that draws (`kit::ui::program_icon_tile` does that).
pub fn exe_icon(path: &Path, px: u32) -> Option<Vec<u8>> {
    if px == 0 || px > MAX {
        return None;
    }
    let module = Module::open(path)?;
    let mut images = module.images();
    images.sort_by_key(|i| rank(i, px));
    // Usually the first one; the next only where Windows cannot make a picture of it.
    images.iter().find_map(|i| Some(fit(&i.rgba()?, i.size, px)))
}

/// The order in which the images suit `px`: exactly that size, then the smallest that is at least twice as large
/// (shrinks cleanly), then the largest. More colours first among equals.
fn rank(image: &Image, px: u32) -> (u8, u32, u16) {
    let colours = u16::MAX - image.bits;
    match image.size {
        s if s == px => (0, 0, colours),
        s if s >= 2 * px => (1, s, colours),
        s => (2, MAX - s, colours),
    }
}

/// An exe opened as a data file: Windows only maps it, none of its code runs.
struct Module(HMODULE);

impl Drop for Module {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

impl Module {
    fn open(path: &Path) -> Option<Module> {
        // Only this very file: a bare name would be searched for, and a name without an ending gets ".dll" – a dot
        // at the end prevents that.
        let path = std::path::absolute(path).ok()?;
        let mut name: Vec<u16> = path.as_os_str().encode_wide().collect();
        if name.contains(&0) || !headers_fit(&path) {
            return None;
        }
        if path.extension().is_none() {
            name.push(b'.' as u16);
        }
        name.push(0);
        let module = unsafe {
            // No message box about a drive without a disk.
            let mut before = 0;
            let quiet = SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, &mut before) != 0;
            let module = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_AS_DATAFILE);
            if quiet {
                SetThreadErrorMode(before, null_mut());
            }
            module
        };
        (!module.is_null()).then_some(Module(module))
    }

    /// The images of the icon group that can be read, in the file's order.
    fn images(&self) -> Vec<Image<'_>> {
        let Some(group) = self.group() else { return vec![] };
        // Reserved, type (1 = icon), count; then 14 bytes per image, the last two its resource number. The size
        // and colours noted there are not used: the image itself says them.
        if group.len() < 6 || u16_at(group, 2) != 1 {
            return vec![];
        }
        group[6..]
            .chunks_exact(14)
            .take(u16_at(group, 4) as usize)
            .filter_map(|entry| {
                let found = unsafe { FindResourceW(self.0, u16_at(entry, 12) as usize as *const u16, RT_ICON) };
                Image::new(self.data(found)?)
            })
            .collect()
    }

    fn group(&self) -> Option<&[u8]> {
        unsafe extern "system" fn first(module: HMODULE, kind: windows_sys::core::PCWSTR, name: windows_sys::core::PCWSTR, found: isize) -> windows_sys::core::BOOL {
            unsafe { *(found as *mut HRSRC) = FindResourceW(module, name, kind) };
            0 // no more
        }
        unsafe {
            let mut found = FindResourceW(self.0, 1 as *const u16, RT_GROUP_ICON);
            if found.is_null() {
                EnumResourceNamesW(self.0, RT_GROUP_ICON, Some(first), &raw mut found as isize);
            }
            self.data(found)
        }
    }

    /// The bytes of a resource – only if all of them really lie in the file.
    fn data(&self, found: HRSRC) -> Option<&[u8]> {
        unsafe {
            // Where the data lies and how long it is (IMAGE_RESOURCE_DATA_ENTRY, 16 bytes).
            if found.is_null() || !readable(found, 16) {
                return None;
            }
            let len = SizeofResource(self.0, found) as usize;
            let data = LockResource(LoadResource(self.0, found));
            (!data.is_null() && len > 0 && readable(data, len)).then(|| std::slice::from_raw_parts(data as *const u8, len))
        }
    }
}

/// Whether the file starts like an exe and is as long as its headers say. Windows believes them: looking for an
/// icon in an exe with a wrong header, or in one that was only half copied, can end our process.
fn headers_fit(path: &Path) -> bool {
    let mut head = vec![];
    let Ok(file) = std::fs::File::open(path) else { return false };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return false };
    if file.take(16 * 1024).read_to_end(&mut head).is_err() || head.len() < 64 || !head.starts_with(b"MZ") {
        return false;
    }
    // "PE\0\0", 20 bytes about the file, 224 or 240 more (32 or 64 bit), then 40 bytes per section.
    let pe = u32_at(&head, 60) as usize;
    let Some(pe) = head.get(pe..).filter(|h| h.len() >= 26 && h.starts_with(b"PE\0\0")) else { return false };
    let more = match u16_at(pe, 24) {
        0x10b => 224,
        0x20b => 240,
        _ => return false,
    };
    let count = u16_at(pe, 6) as usize;
    u16_at(pe, 20) as usize == more
        && pe.get(24 + more..24 + more + 40 * count).is_some_and(|sections| {
            // Length and place of the section's bytes in the file.
            sections.chunks_exact(40).all(|s| u32_at(s, 16) == 0 || u32_at(s, 20) as u64 + u32_at(s, 16) as u64 <= len)
        })
}

/// Whether these bytes may be read. Windows does not check where a damaged exe says its resources are.
fn readable(start: *const core::ffi::c_void, len: usize) -> bool {
    unsafe {
        let mut area: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        VirtualQuery(start, &mut area, size_of::<MEMORY_BASIC_INFORMATION>()) != 0
            && area.State == MEM_COMMIT
            && area.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0
            && (start as usize).checked_add(len).is_some_and(|end| end <= area.BaseAddress as usize + area.RegionSize)
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// One image of an icon: a PNG file, or a bitmap with the mask below it.
struct Image<'a> {
    /// Width and height. The few images that are not square are stretched to it by Windows, as in Explorer.
    size: u32,
    bits: u16,
    data: &'a [u8],
}

impl Image<'_> {
    /// `None` for what is empty, too large, or shorter than its own header says.
    fn new(data: &[u8]) -> Option<Image<'_>> {
        let (width, height, bits) = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            // The first chunk is IHDR: width and height, highest byte first.
            if data.len() < 33 || &data[12..16] != b"IHDR" {
                return None;
            }
            (u32_at(data, 16).swap_bytes(), u32_at(data, 20).swap_bytes(), 32)
        } else {
            if data.len() < 40 || u32_at(data, 0) != 40 || u32_at(data, 16) != BI_RGB {
                return None;
            }
            // Picture and mask on top of each other: twice as high as wide.
            let (width, height, bits) = (u32_at(data, 4), u32_at(data, 8) / 2, u16_at(data, 14));
            if width > MAX || height > MAX || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) {
                return None;
            }
            let colours = match (u32_at(data, 32), bits) {
                (0, 1..=8) => 1 << bits,
                (n, _) => n as u64,
            };
            let row = |bits: u64| (width as u64 * bits).div_ceil(32) * 4;
            if (data.len() as u64) < 40 + colours * 4 + (row(bits as u64) + row(1)) * height as u64 {
                return None;
            }
            (width, height, bits)
        };
        let fits = |n| (1..=MAX).contains(&n);
        (fits(width) && fits(height)).then_some(Image { size: width.max(height), bits, data })
    }

    /// The picture in its own size, RGBA with straight alpha. `None` if Windows cannot read it or nothing is on it.
    fn rgba(&self) -> Option<Vec<u8>> {
        let size = self.size as i32;
        let px = unsafe {
            // 0x00030000: the version of the format, always this one.
            let icon = CreateIconFromResourceEx(self.data.as_ptr(), self.data.len() as u32, 1, 0x0003_0000, size, size, LR_DEFAULTCOLOR);
            if icon.is_null() {
                return None;
            }
            let px = pixels(icon, size, true);
            DestroyIcon(icon);
            px?
        };
        px.iter().any(|p| p >> 24 != 0).then(|| px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect())
    }
}

/// An icon of `size`×`size` as BGRA pixels with straight alpha, row by row; `None` if it cannot be read. An icon
/// without alpha (old 24-bit ones) counts as opaque – with `masked`, except where its mask lets the ground through.
pub(crate) fn pixels(icon: HICON, size: i32, masked: bool) -> Option<Vec<u32>> {
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(icon, &mut info) == 0 {
            return None;
        }
        let screen = GetDC(null_mut());
        let read = |bitmap: HBITMAP| {
            let mut px = vec![0u32; (size * size) as usize];
            let mut bi = bitmap_info(size);
            let ok = !bitmap.is_null() && GetDIBits(screen, bitmap, 0, size as u32, px.as_mut_ptr().cast(), &mut bi, DIB_RGB_COLORS) == size;
            ok.then_some(px)
        };
        let mut px = read(info.hbmColor);
        if let Some(px) = px.as_mut().filter(|px| px.iter().all(|p| p >> 24 == 0)) {
            px.iter_mut().for_each(|p| *p |= 0xff00_0000);
            if let Some(mask) = masked.then(|| read(info.hbmMask)).flatten() {
                // White in the mask: nothing here.
                px.iter_mut().zip(mask).filter(|(_, m)| m & 0x00ff_ffff != 0).for_each(|(p, _)| *p = 0);
            }
        }
        ReleaseDC(null_mut(), screen);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        px
    }
}

/// A 32-bit top-down bitmap of `size`×`size`.
pub(crate) fn bitmap_info(size: i32) -> BITMAPINFO {
    let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = -size;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi
}

/// A square RGBA picture of `from` pixels in `to` pixels: each new pixel is the average of the area it covers, a
/// colour counting as much as it is opaque – else the invisible pixels around an icon would darken its edge.
fn fit(rgba: &[u8], from: u32, to: u32) -> Vec<u8> {
    if from == to {
        return rgba.to_vec();
    }
    // Which old pixels a new one covers, and how much of each – both in units of 1/to of an old pixel.
    let cover: Vec<Vec<(usize, u64)>> = (0..to)
        .map(|n| {
            let (start, end) = (n * from, (n + 1) * from);
            (start / to..end.div_ceil(to)).map(|o| (o as usize, (end.min((o + 1) * to) - start.max(o * to)) as u64)).collect()
        })
        .collect();
    let area = from as u64 * from as u64;
    let mut out = Vec::with_capacity((to * to * 4) as usize);
    for rows in &cover {
        for columns in &cover {
            let (mut colour, mut alpha) = ([0u64; 3], 0u64);
            for &(y, h) in rows {
                for &(x, w) in columns {
                    let p = &rgba[(y * from as usize + x) * 4..][..4];
                    let a = p[3] as u64 * w * h;
                    alpha += a;
                    (0..3).for_each(|i| colour[i] += p[i] as u64 * a);
                }
            }
            out.extend(colour.map(|c| if alpha == 0 { 0 } else { ((c + alpha / 2) / alpha) as u8 }));
            out.push(((alpha + area / 2) / area) as u8);
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use windows_sys::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};

    /// A file of its own in the temp folder, gone at the end.
    pub(crate) struct Temp(pub PathBuf);
    impl Temp {
        pub(crate) fn new(name: &str, content: &[u8]) -> Temp {
            let path = std::env::temp_dir().join(format!("kit-icon-{}-{name}", std::process::id()));
            std::fs::write(&path, content).unwrap();
            Temp(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn put16(out: &mut Vec<u8>, v: &[u16]) {
        v.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }
    fn put32(out: &mut Vec<u8>, v: &[u32]) {
        v.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }

    /// Where the resources start in a file made by `exe`.
    const RSRC: usize = 0x200;

    /// The smallest exe Windows opens: headers and these resources (kind, number, data – sorted).
    fn exe(resources: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut kinds: Vec<u16> = resources.iter().map(|r| r.0).collect();
        kinds.dedup();
        let table = |out: &mut Vec<u8>, entries: &[(u32, u32)]| {
            put32(out, &[0, 0, 0]);
            put16(out, &[0, entries.len() as u16]);
            entries.iter().for_each(|&(name, at)| put32(out, &[name, at]));
        };
        let (kinds_len, count) = (16 + 8 * kinds.len(), resources.len());
        let languages = kinds_len + 16 * kinds.len() + 8 * count;
        let entries = languages + 24 * count;
        let mut rsrc = vec![];
        const SUB: u32 = 0x8000_0000;
        let mut at = kinds_len;
        let mut top = vec![];
        for k in &kinds {
            top.push((*k as u32, SUB | at as u32));
            at += 16 + 8 * resources.iter().filter(|r| r.0 == *k).count();
        }
        table(&mut rsrc, &top);
        for k in &kinds {
            let of_kind = resources.iter().enumerate().filter(|(_, r)| r.0 == *k);
            table(&mut rsrc, &of_kind.map(|(i, r)| (r.1 as u32, SUB | (languages + 24 * i) as u32)).collect::<Vec<_>>());
        }
        (0..count).for_each(|i| table(&mut rsrc, &[(0x409, (entries + 16 * i) as u32)]));
        let mut at = entries + 16 * count;
        for (_, _, data) in resources {
            put32(&mut rsrc, &[0x1000 + at as u32, data.len() as u32, 0, 0]);
            at += data.len().next_multiple_of(8);
        }
        for (_, _, data) in resources {
            rsrc.extend(data);
            rsrc.resize(rsrc.len() + data.len().next_multiple_of(8) - data.len(), 0);
        }
        let raw = rsrc.len().next_multiple_of(0x200);

        let mut out = b"MZ".to_vec();
        out.resize(60, 0);
        put32(&mut out, &[64]);
        out.extend(b"PE\0\0");
        put16(&mut out, &[0x8664, 1]);
        put32(&mut out, &[0, 0, 0]);
        put16(&mut out, &[240, 0x22, 0x20b, 0]);
        put32(&mut out, &[0, raw as u32, 0, 0, 0x1000, 0x4000_0000, 1, 0x1000, 0x200]);
        put16(&mut out, &[6, 0, 0, 0, 6, 0, 0, 0]);
        put32(&mut out, &[0x1000 + raw.next_multiple_of(0x1000) as u32, RSRC as u32, 0]);
        put16(&mut out, &[3, 0]);
        put32(&mut out, &[0x10_0000, 0, 0x1000, 0, 0x10_0000, 0, 0x1000, 0, 0, 16]);
        put32(&mut out, &[0, 0, 0, 0, 0x1000, rsrc.len() as u32]);
        put32(&mut out, &[0; 26]);
        out.extend(b".rsrc\0\0\0");
        put32(&mut out, &[rsrc.len() as u32, 0x1000, raw as u32, RSRC as u32, 0, 0, 0, 0x4000_0040]);
        out.resize(RSRC, 0);
        out.extend(rsrc);
        out.resize(RSRC + raw, 0);
        out
    }

    /// An exe whose icon group has this number and these images.
    fn exe_with(group: u16, images: &[Vec<u8>]) -> Vec<u8> {
        let mut directory = vec![];
        put16(&mut directory, &[0, 1, images.len() as u16]);
        let mut resources = vec![];
        for (i, image) in images.iter().enumerate() {
            put16(&mut directory, &[0, 0, 1, 32]);
            put32(&mut directory, &[image.len() as u32]);
            put16(&mut directory, &[i as u16 + 1]);
            resources.push((3, i as u16 + 1, image.clone()));
        }
        resources.push((14, group, directory));
        exe(&resources)
    }

    /// A 32-bit image, BGRA per place from the top left.
    fn image(size: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = vec![];
        put32(&mut out, &[40, size, size * 2]);
        put16(&mut out, &[1, 32]);
        put32(&mut out, &[0; 6]);
        (0..size).rev().for_each(|y| (0..size).for_each(|x| out.extend(at(x, y))));
        out.resize(out.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
        out
    }

    /// An exe whose icon is one colour (RGB), 16 and 48 px.
    pub(crate) fn plain_exe([r, g, b]: [u8; 3]) -> Vec<u8> {
        exe_with(1, &[image(16, |_, _| [b, g, r, 255]), image(48, |_, _| [b, g, r, 255])])
    }

    fn explorer() -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe")
    }

    /// Which image was taken, by its red.
    fn red(content: &[u8], px: u32) -> Option<u8> {
        let file = Temp::new(&format!("red-{px}-{:?}.exe", std::thread::current().id()).replace(['(', ')'], ""), content);
        exe_icon(&file.0, px).map(|p| p[0])
    }

    #[test]
    fn a_real_exe_gives_its_icon() {
        for px in [22, 40, 256] {
            let got = exe_icon(&explorer(), px).unwrap();
            assert_eq!(got.len(), (px * px * 4) as usize);
            assert!(got.chunks(4).any(|p| p[3] == 255), "{px}: something to see");
            assert!(got.chunks(4).any(|p| p[3] == 0), "{px}: the corners stay free");
        }
    }

    #[test]
    fn no_icon_no_picture() {
        // The test program itself is an exe without an icon – the generic one of Windows must not come back.
        assert_eq!(exe_icon(&std::env::current_exe().unwrap(), 32), None);
        let text = Temp::new("text.txt", b"just a text, long enough to be looked at");
        assert_eq!(exe_icon(&text.0, 32), None);
        let empty = Temp::new("empty.exe", b"");
        assert_eq!(exe_icon(&empty.0, 32), None);
        assert_eq!(exe_icon(&text.0.with_extension("gone.exe"), 32), None);
        assert_eq!(exe_icon(&std::env::temp_dir(), 32), None, "a folder");
        assert_eq!(exe_icon(Path::new("kernel32"), 32), None, "nothing is searched for");
        assert_eq!(exe_icon(&explorer(), 0), None);
        assert_eq!(exe_icon(&explorer(), 100_000), None);
    }

    #[test]
    fn the_size_that_suits() {
        let of = |size: u32| image(size, move |_, _| [0, 0, size as u8, 255]);
        let all = exe_with(1, &[of(16), of(20), of(32), of(48), of(64)]);
        for (px, taken) in [(20, 20), (48, 48), (16, 16), (22, 48), (24, 48), (15, 32), (33, 64), (40, 64), (200, 64)] {
            assert_eq!(red(&all, px), Some(taken), "{px} px");
        }
    }

    #[test]
    fn group_1_else_the_first() {
        assert_eq!(red(&exe_with(7, &[image(16, |_, _| [0, 0, 70, 255])]), 16), Some(70));
        let group = |id: u16| [&[0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0][..], &id.to_le_bytes()].concat();
        let two = |a: u16, b: u16| {
            let images = [80, 90].map(|red| image(16, move |_, _| [0, 0, red, 255]));
            exe(&[(3, 1, images[0].clone()), (3, 2, images[1].clone()), (14, a, group(1)), (14, b, group(2))])
        };
        assert_eq!(red(&two(1, 2), 16), Some(80));
        assert_eq!(red(&two(2, 5), 16), Some(80));
    }

    /// A PNG as our .ico files hold it (8 bits RGBA, not interlaced), read without Windows.
    fn unpack(png: &[u8], size: usize) -> Vec<u8> {
        assert_eq!(png[24..29], [8, 6, 0, 0, 0], "another kind of PNG");
        let (mut at, mut packed) = (8, vec![]);
        while at < png.len() {
            let len = u32_at(png, at).swap_bytes() as usize;
            if &png[at + 4..at + 8] == b"IDAT" {
                packed.extend(&png[at + 8..at + 8 + len]);
            }
            at += len + 12;
        }
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&packed).unwrap();
        let row = size * 4;
        let mut out: Vec<u8> = vec![0; row]; // a row above the first
        for line in raw.chunks(row + 1) {
            for (x, &v) in line[1..].iter().enumerate() {
                let up = out[out.len() - row] as i32;
                let (left, corner) = if x < 4 { (0, 0) } else { (out[out.len() - 4] as i32, out[out.len() - row - 4] as i32) };
                let guess = match line[0] {
                    0 => 0,
                    1 => left,
                    2 => up,
                    3 => (left + up) / 2,
                    _ => {
                        let near = |v: i32| (left + up - corner - v).abs();
                        [left, up, corner].into_iter().min_by_key(|&v| near(v)).unwrap()
                    }
                };
                out.push(v.wrapping_add(guess as u8));
            }
        }
        out.split_off(row)
    }

    /// The Toolbox's own icon, laid into an exe: the picture is the one in the .ico, pixel by pixel.
    #[test]
    fn our_own_icon_comes_out_unchanged() {
        let ico = include_bytes!("../../toolbox/assets/toolbox.ico");
        let images: Vec<Vec<u8>> = ico[6..]
            .chunks(16)
            .take(u16_at(ico, 4) as usize)
            .map(|e| ico[u32_at(e, 12) as usize..][..u32_at(e, 8) as usize].to_vec())
            .collect();
        let file = Temp::new("own.exe", &exe_with(1, &images));
        for data in &images {
            let i = Image::new(data).unwrap();
            let got = exe_icon(&file.0, i.size).unwrap();
            // The colour of an invisible pixel does not matter.
            let visible = |rgba: &[u8]| rgba.chunks(4).map(|p| if p[3] == 0 { [0; 4] } else { [p[0], p[1], p[2], p[3]] }).collect::<Vec<_>>();
            assert!(visible(&got) == visible(&unpack(data, i.size as usize)), "{} px", i.size);
        }
    }

    #[test]
    fn shrinking_averages_what_is_visible() {
        // 2×2 to 1: white opaque, black invisible – white at a quarter, not grey.
        let two = [[255, 255, 255, 255], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]].concat();
        assert_eq!(fit(&two, 2, 1), [255, 255, 255, 64]);
        // 3 to 2: the middle belongs half to each side.
        let row = [[90, 0, 0, 255], [30, 0, 0, 255], [0, 0, 0, 255]].concat();
        assert_eq!(fit(&row.repeat(3), 3, 2)[..8], [70, 0, 0, 255, 10, 0, 0, 255]);
        // One colour stays that colour in every size, up and down.
        for (from, to) in [(256, 22), (48, 40), (16, 40), (1, 7), (7, 1)] {
            let plain = [12, 34, 56, 200].repeat((from * from) as usize);
            assert_eq!(fit(&plain, from, to), [12, 34, 56, 200].repeat((to * to) as usize), "{from} to {to}");
        }
    }

    /// 32 wide and 16 high: the whole picture, stretched to a square.
    #[test]
    fn an_icon_that_is_not_square() {
        let mut wide = image(32, |x, _| [0, 0, if x < 16 { 60 } else { 70 }, 255]);
        wide[8..12].copy_from_slice(&32u32.to_le_bytes());
        let file = Temp::new("wide.exe", &exe_with(1, &[wide]));
        // The mask is read from the middle of the pixels, which does not matter: there is alpha.
        let got = exe_icon(&file.0, 32).unwrap();
        assert_eq!([got[0], got[31 * 4], got[31 * 32 * 4], got[(32 * 32 - 1) * 4]], [60, 70, 60, 70]);
    }

    /// An icon without alpha: its mask says what is free.
    #[test]
    fn an_old_icon_keeps_its_mask() {
        let mut old = image(16, |x, _| if x < 8 { [1, 2, 3, 0] } else { [0, 0, 0, 0] });
        let mask = old.len() - 64;
        old[mask..].chunks_mut(4).for_each(|row| row[1] = 0xff);
        let file = Temp::new("old.exe", &exe_with(1, &[old]));
        let got = exe_icon(&file.0, 16).unwrap();
        assert_eq!(got[..4], [3, 2, 1, 255]);
        assert_eq!(got[8 * 4..][..4], [0, 0, 0, 0]);
    }

    #[test]
    fn implausible_images_are_passed_over() {
        let good = image(16, |_, _| [0, 0, 50, 255]);
        let png = |w: u32, h: u32| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 6, 0, 0, 0, 0, 0, 0, 0]].concat();
        let changed = |at: usize, v: u32| {
            let mut i = image(32, |_, _| [0, 0, 60, 255]);
            i[at..at + 4].copy_from_slice(&v.to_le_bytes());
            i
        };
        let bad = [
            png(60_000, 60_000),
            png(0, 0),
            png(32, 32), // the header is fine, the picture is missing
            changed(4, 0x7fff_ffff),
            changed(4, 0),
            changed(8, 0xffff_ffc0),
            changed(8, 0),
            changed(8, 80),
            changed(14, 77),
            changed(16, 9),
            changed(32, u32::MAX),
            changed(0, 12),
            image(32, |_, _| [0; 4])[..500].to_vec(),
            vec![1, 2, 3],
        ];
        for (i, b) in bad.iter().enumerate() {
            assert_eq!(red(&exe_with(1, &[b.clone(), good.clone()]), 32), Some(50), "case {i}");
            assert_eq!(red(&exe_with(1, &[b.clone()]), 32), None, "case {i} alone");
        }
    }

    /// Cut off anywhere, or with wrong bytes in it: a picture or none, never a crash.
    #[test]
    fn a_damaged_file_does_no_harm() {
        let whole = plain_exe([1, 2, 3]);
        let file = Temp::new("damaged.exe", &whole);
        let tables = RSRC..RSRC + 0x140;
        for end in (0..whole.len()).step_by(211).chain(tables.clone().step_by(8)) {
            std::fs::write(&file.0, &whole[..end]).unwrap();
            exe_icon(&file.0, 16);
        }
        // From where the headers are to the end of the resource tables.
        for (i, at) in (0x3c..0x188).chain(tables).step_by(4).enumerate() {
            let wrong = [0x0000_2ff0u32, 0xffff_ffff, 0x7fff_fff0][i % 3];
            let mut broken = whole.clone();
            broken[at..at + 4].copy_from_slice(&wrong.to_le_bytes());
            std::fs::write(&file.0, &broken).unwrap();
            exe_icon(&file.0, 16);
        }
        // The one that ended the process before `headers_fit`: the length of the second header.
        let mut broken = whole.clone();
        broken[0x54..0x56].copy_from_slice(&0x2ff0u16.to_le_bytes());
        std::fs::write(&file.0, &broken).unwrap();
        assert_eq!(exe_icon(&file.0, 16), None);
        std::fs::write(&file.0, &whole).unwrap();
        assert!(exe_icon(&file.0, 16).is_some());
    }

    #[test]
    fn a_thousand_icons_leave_no_handles() {
        let count = || [GR_GDIOBJECTS, GR_USEROBJECTS].map(|kind| unsafe { GetGuiResources(GetCurrentProcess(), kind) });
        let text = Temp::new("handles.txt", b"no exe");
        let broken = Temp::new("handles.exe", &exe_with(1, &[[b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x20\0\0\0\x20".to_vec(), vec![0; 9]].concat()]));
        let good = Temp::new("handles-good.exe", &plain_exe([9, 9, 9]));
        let real = explorer();
        for (path, px, there) in [(&real, 22, true), (&real, 256, true), (&good.0, 16, true), (&broken.0, 32, false), (&text.0, 22, false)] {
            // Once before counting: Windows keeps a few things from the first time.
            assert_eq!(exe_icon(path, px).is_some(), there);
            let before = count();
            for _ in 0..200 {
                exe_icon(path, px);
            }
            let after = count();
            // Other tests run in this process at the same time and hold a few of their own; one left behind per
            // icon would be 200.
            for (b, a) in before.iter().zip(after) {
                assert!(a < b + 50, "{} at {px}: {before:?} -> {after:?}", path.display());
            }
        }
    }
}
